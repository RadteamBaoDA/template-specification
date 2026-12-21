use super::{manifest, resolver, resolver::ROOTS, security};
use crate::{
    achl,
    agent::skills::Skill,
    mcp_client::McpManager,
};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const MAX_REMOTE_RESOURCE_BYTES: u64 = super::executor::LIMIT;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteResourceKey {
    pub server: String,
    pub skill: String,
    pub resource: String,
}

impl RemoteResourceKey {
    pub fn namespace(&self) -> Result<String, String> {
        manifest::remote_skill_namespace(&self.server, &self.skill)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteResourceEntry {
    pub server: String,
    pub skill: String,
    pub resource: String,
    pub uri: String,
    pub version: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

impl RemoteResourceEntry {
    pub fn key(&self) -> RemoteResourceKey {
        RemoteResourceKey {
            server: self.server.clone(),
            skill: self.skill.clone(),
            resource: self.resource.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CachedRemoteResource {
    generation: u64,
    version: String,
    size: u64,
    sha256: String,
    bytes: Vec<u8>,
}

/// Strictly verifies a resource's byte length and SHA-256 digest (case-insensitive 64 hex chars).
pub fn verify_resource(
    bytes: &[u8],
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), String> {
    if !manifest::is_valid_sha256_hex(expected_sha256) {
        return Err("Invalid expected SHA-256 digest (expected 64 hex characters)".into());
    }
    let actual_size = bytes.len() as u64;
    if actual_size != expected_size {
        return Err(format!(
            "Resource size mismatch: expected {expected_size} bytes, got {actual_size}"
        ));
    }
    let actual_sha = achl::sha256_hex(bytes);
    if !actual_sha.eq_ignore_ascii_case(expected_sha256) {
        return Err(format!(
            "Resource SHA-256 mismatch: expected {expected_sha256}, got {actual_sha}"
        ));
    }
    Ok(())
}

/// Lazy, digest-verified cache for trusted remote MCP skill resources.
/// Default allowlist is empty: remote servers are denied unless explicitly trusted.
#[derive(Clone, Debug)]
pub struct RemoteSkillCache {
    trusted_servers: HashSet<String>,
    max_bytes: u64,
    staging_root: Option<PathBuf>,
    manifest: BTreeMap<RemoteResourceKey, RemoteResourceEntry>,
    namespaces: BTreeMap<String, String>,
    server_generations: HashMap<String, u64>,
    cached: HashMap<RemoteResourceKey, CachedRemoteResource>,
}

impl Default for RemoteSkillCache {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl RemoteSkillCache {
    pub fn new(trusted_skill_servers: Vec<String>) -> Self {
        Self::with_max_bytes(trusted_skill_servers, MAX_REMOTE_RESOURCE_BYTES)
    }

    pub fn with_max_bytes(trusted_skill_servers: Vec<String>, max_bytes: u64) -> Self {
        Self {
            trusted_servers: trusted_skill_servers.into_iter().collect(),
            max_bytes,
            staging_root: None,
            manifest: BTreeMap::new(),
            namespaces: BTreeMap::new(),
            server_generations: HashMap::new(),
            cached: HashMap::new(),
        }
    }

    pub fn with_root(
        staging_root: PathBuf,
        trusted_skill_servers: Vec<String>,
        max_bytes: u64,
    ) -> Self {
        let mut cache = Self::with_max_bytes(trusted_skill_servers, max_bytes);
        cache.staging_root = Some(staging_root);
        cache
    }

    pub fn is_trusted_server(&self, server: &str) -> bool {
        self.trusted_servers.contains(server)
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn cached_count(&self) -> usize {
        self.cached.len()
    }

    pub fn contains(&self, key: &RemoteResourceKey) -> bool {
        self.cached.contains_key(key)
    }

    pub fn invalidate_server(&mut self, server: &str) {
        self.cached.retain(|k, _| k.server != server);
    }

    pub fn invalidate_resource(&mut self, key: &RemoteResourceKey) {
        self.cached.remove(key);
    }

    /// Registers a validated batch of remote resource manifest entries without fetching any bytes.
    /// Rejects malformed entries, oversized items, and case-insensitive collisions.
    /// Updating an existing exact key with a new digest/size/version invalidates its cached bytes.
    pub fn register_manifest(&mut self, entries: Vec<RemoteResourceEntry>) -> Result<(), String> {
        manifest::validate_remote_manifest(&entries, self.max_bytes)?;
        for entry in &entries {
            let ns = format!("{}/{}", entry.server, entry.skill);
            let ns_key = ns.to_ascii_lowercase();
            if let Some(existing_ns) = self.namespaces.get(&ns_key)
                && existing_ns != &ns
            {
                return Err(format!(
                    "Remote skill namespace collision between {existing_ns:?} and {ns:?}"
                ));
            }
            let exact_key = entry.key();
            if let Some(existing_key) = self.manifest.keys().find(|k| {
                k.server.eq_ignore_ascii_case(&exact_key.server)
                    && k.skill.eq_ignore_ascii_case(&exact_key.skill)
                    && k.resource.eq_ignore_ascii_case(&exact_key.resource)
                    && **k != exact_key
            }) {
                return Err(format!(
                    "Remote skill resource collision between {}/{}/{} and {}/{}/{}",
                    existing_key.server,
                    existing_key.skill,
                    existing_key.resource,
                    entry.server,
                    entry.skill,
                    entry.resource
                ));
            }
        }
        for entry in entries {
            let ns = format!("{}/{}", entry.server, entry.skill);
            self.namespaces.insert(ns.to_ascii_lowercase(), ns);
            let key = entry.key();
            if let Some(prev) = self.cached.get(&key)
                && (prev.version != entry.version
                    || prev.size != entry.size
                    || !prev.sha256.eq_ignore_ascii_case(&entry.sha256))
            {
                self.cached.remove(&key);
            }
            self.manifest.insert(key, entry);
        }
        Ok(())
    }

    /// Always denies script execution for remote skills; remote content is strictly data.
    pub fn run_script(&self, server: &str, skill: &str, script: &str) -> Result<Vec<u8>, String> {
        super::runtime::deny_remote_script_execution(server, skill, script)
    }

    fn preflight(&mut self, entry: &RemoteResourceEntry, generation: u64) -> Result<(), String> {
        if !self.is_trusted_server(&entry.server) {
            return Err(format!(
                "Remote skill server {:?} is not in trusted_skill_servers allowlist",
                entry.server
            ));
        }
        manifest::validate_remote_entry(entry, self.max_bytes)?;
        if !entry.approved {
            return Err("Resource access not approved".into());
        }
        let registered = self
            .manifest
            .get(&entry.key())
            .ok_or_else(|| "Remote resource is not present in the current trusted manifest".to_owned())?;
        if registered != entry {
            return Err("Remote resource does not match the current trusted manifest".into());
        }
        if let Some(prev_gen) = self.server_generations.insert(entry.server.clone(), generation)
            && prev_gen != generation
        {
            self.invalidate_server(&entry.server);
        }
        Ok(())
    }

    fn cached_hit(&self, key: &RemoteResourceKey, entry: &RemoteResourceEntry, generation: u64) -> Option<Vec<u8>> {
        let item = self.cached.get(key)?;
        if item.generation == generation
            && item.version == entry.version
            && item.size == entry.size
            && item.sha256.eq_ignore_ascii_case(&entry.sha256)
        {
            Some(item.bytes.clone())
        } else {
            None
        }
    }

    fn authorize_and_store(
        &mut self,
        entry: &RemoteResourceEntry,
        generation: u64,
        bytes: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        if bytes.len() as u64 > self.max_bytes {
            return Err(format!(
                "Remote resource exceeded size limit ({} > {} bytes)",
                bytes.len(),
                self.max_bytes
            ));
        }
        verify_resource(&bytes, entry.size, &entry.sha256)?;
        if let Some(ref root) = self.staging_root {
            stage_and_authorize(root, entry, &bytes)?;
        }
        let key = entry.key();
        self.cached.insert(
            key,
            CachedRemoteResource {
                generation,
                version: entry.version.clone(),
                size: entry.size,
                sha256: entry.sha256.to_ascii_lowercase(),
                bytes: bytes.clone(),
            },
        );
        Ok(bytes)
    }

    /// Lazily fetches and verifies a single trusted remote resource using a caller-supplied fetcher.
    pub fn load_lazy<F>(
        &mut self,
        entry: &RemoteResourceEntry,
        generation: u64,
        fetch: F,
    ) -> Result<Vec<u8>, String>
    where
        F: FnOnce(&RemoteResourceEntry) -> Result<Vec<u8>, String>,
    {
        self.preflight(entry, generation)?;
        let key = entry.key();
        if let Some(hit) = self.cached_hit(&key, entry, generation) {
            return Ok(hit);
        }
        // Invalidate stale entry immediately before attempting refresh.
        self.cached.remove(&key);
        let bytes = fetch(entry)?;
        self.authorize_and_store(entry, generation, bytes)
    }

    /// Lazily fetches, bounds, verifies, and caches a single trusted remote resource via `McpManager`.
    pub async fn load_from_mcp(
        &mut self,
        mcp: &McpManager,
        entry: &RemoteResourceEntry,
    ) -> Result<Vec<u8>, String> {
        if !self.is_trusted_server(&entry.server) {
            return Err(format!(
                "Remote skill server {:?} is not in trusted_skill_servers allowlist",
                entry.server
            ));
        }
        manifest::validate_remote_entry(entry, self.max_bytes)?;
        if !entry.approved {
            return Err("Resource access not approved".into());
        }
        let generation = mcp.server_generation(&entry.server)?;
        self.preflight(entry, generation)?;
        let key = entry.key();
        if let Some(hit) = self.cached_hit(&key, entry, generation) {
            return Ok(hit);
        }
        // Invalidate stale entry immediately before fetching.
        self.cached.remove(&key);
        let max_bytes = usize::try_from(self.max_bytes)
            .map_err(|_| "Remote resource size limit overflow".to_owned())?;
        let contents = match mcp
            .read_resource_bounded(&entry.server, &entry.uri, max_bytes)
            .await
        {
            Ok(c) => c,
            Err(err) => {
                if mcp.server_generation(&entry.server).ok() != Some(generation) {
                    self.invalidate_server(&entry.server);
                }
                return Err(err);
            }
        };
        if contents.len() != 1 {
            return Err(format!(
                "Expected exactly 1 resource content item for {:?}, got {}",
                entry.uri,
                contents.len()
            ));
        }
        let item = &contents[0];
        if item.uri.as_deref() != Some(entry.uri.as_str()) {
            return Err(format!(
                "Remote resource URI mismatch: expected {:?}, got {:?}",
                entry.uri, item.uri
            ));
        }
        let bytes = match (&item.text, &item.blob) {
            (Some(text), None) => text.as_bytes().to_vec(),
            (None, Some(blob)) => base64::engine::general_purpose::STANDARD
                .decode(blob)
                .map_err(|_| "Invalid base64 encoding in remote skill resource".to_owned())?,
            _ => {
                return Err(format!(
                    "Remote resource {:?} must contain exactly one of text or blob",
                    entry.uri
                ));
            }
        };
        if mcp.server_generation(&entry.server)? != generation {
            self.invalidate_server(&entry.server);
            return Err("Remote MCP connection changed while reading a skill resource".into());
        }
        self.authorize_and_store(entry, generation, bytes)
    }
}

fn stage_and_authorize(
    staging_root: &Path,
    entry: &RemoteResourceEntry,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    if achl::is_symlink_or_reparse(
        &fs::symlink_metadata(staging_root).map_err(|_| "Missing remote skill staging root")?,
    ) {
        return Err("Linked remote skill staging root".into());
    }
    let ns_root = staging_root.join(&entry.server).join(&entry.skill);
    fs::create_dir_all(&ns_root).map_err(|_| "Cannot create remote skill namespace dir")?;
    let rel = manifest::validate_remote_resource_path(&entry.resource)?;
    let target = ns_root.join(&rel);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|_| "Cannot create remote resource parent dir")?;
    }
    // Check no symlink/reparse exists along the namespace or target before writing.
    achl::walk_and_check_no_links(staging_root, &format!("{}/{}", entry.server, entry.skill))
        .map_err(|_| "Linked remote skill namespace dir")?;
    if target.try_exists().map_err(|_| "Target inaccessible")? {
        let meta = fs::symlink_metadata(&target).map_err(|_| "Target inaccessible")?;
        if achl::is_symlink_or_reparse(&meta) {
            return Err("Linked remote resource target".into());
        }
        fs::remove_file(&target).map_err(|_| "Cannot replace cached remote resource")?;
    }
    publish(&target, bytes)?;
    resolver::authorize_resource(&ns_root, Path::new(&rel), entry.approved)
}

pub(super) fn list(skill: &Skill) -> Result<Vec<String>, String> {
    let root = &skill.base_dir;
    if achl::is_symlink_or_reparse(&fs::symlink_metadata(root).map_err(|_| "Missing skill root")?) {
        return Err("Linked skill root".into());
    }
    let mut files = vec![];
    let mut count = 0;
    let mut dirs = ROOTS.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    while let Some(dir) = dirs.pop() {
        let path = root.join(&dir);
        if !path.try_exists().map_err(|_| "Resource inaccessible")? {
            continue;
        }
        achl::walk_and_check_no_links(root, &dir).map_err(|_| "Linked resource directory")?;
        for file in fs::read_dir(path).map_err(|_| "Resource directory inaccessible")? {
            count += 1;
            if count > 1024 {
                return Err("Skill resource limit".into());
            }
            let entry = file.map_err(|_| "Resource inaccessible")?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Invalid filename")?;
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "__pycache__") {
                continue;
            }
            let rel = security::relative(&format!("{dir}/{name}"))?;
            let ty = entry.file_type().map_err(|_| "Resource inaccessible")?;
            if ty.is_dir() {
                dirs.push(rel)
            } else if ty.is_file() {
                files.push(rel)
            }
        }
    }
    files.sort();
    Ok(files)
}
pub(super) fn publish(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = fs::File::create_new(target).map_err(|_| "Cannot create output")?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(target);
        return Err("Output write failed".into());
    }
    Ok(())
}
