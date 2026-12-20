import { useState, type FormEvent } from "react";
import { ApiError, createProvider, deleteProvider, updateProvider, type Provider, type ProviderInput } from "./api";

interface Props {
  providers: Provider[];
  loading: boolean;
  loadError: string | null;
  onReload: () => void;
  onSaved: (id: string) => void;
}

type Editing = { mode: "new" } | { mode: "edit"; provider: Provider } | null;

export function Providers({ providers, loading, loadError, onReload, onSaved }: Props) {
  const [editing, setEditing] = useState<Editing>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  async function remove(p: Provider) {
    setBusyId(p.id);
    setActionError(null);
    try {
      await deleteProvider(p.id);
      setDeleting(null);
      onReload();
    } catch (err) {
      setActionError(describe(err, "Delete failed."));
    } finally {
      setBusyId(null);
    }
  }

  if (editing) {
    return (
      <section className="panel" aria-labelledby="provider-form-title">
        <h2 id="provider-form-title">{editing.mode === "new" ? "Add provider" : "Edit provider"}</h2>
        <ProviderForm
          key={editing.mode === "edit" ? editing.provider.id : "new"}
          provider={editing.mode === "edit" ? editing.provider : null}
          onCancel={() => setEditing(null)}
          onSaved={(id) => {
            setEditing(null);
            onSaved(id);
          }}
        />
      </section>
    );
  }

  return (
    <section className="panel" aria-labelledby="providers-title">
      <div className="row">
        <h2 id="providers-title">Providers</h2>
        <button type="button" onClick={() => setEditing({ mode: "new" })}>
          Add provider
        </button>
      </div>
      {loading && <p role="status">Loading providers…</p>}
      {loadError && (
        <p role="alert">
          {loadError} <button type="button" onClick={onReload}>Retry</button>
        </p>
      )}
      {!loading && !loadError && providers.length === 0 && (
        <p>No providers yet. Add one to enable sending.</p>
      )}
      {actionError && <p role="alert">{actionError}</p>}
      <ul className="list">
        {providers.map((p) => {
          // Seeded from AGENT_MODELS: the server refuses edits and deletes, so the controls are not offered.
          const envManaged = (p as Provider & { envManaged?: boolean }).envManaged === true;
          return (
          <li key={p.id} className="card">
            <div>
              <strong>{p.name}</strong>
              <div className="muted">{p.model}</div>
              <div className="muted">{p.hasKey ? "Key saved (hidden)" : "No key"}</div>
              {envManaged && <div className="muted">Managed by AGENT_MODELS (read-only here)</div>}
            </div>
            {!envManaged && (
            <div className="actions">
              <button type="button" onClick={() => setEditing({ mode: "edit", provider: p })}>
                Edit
              </button>
              {deleting === p.id ? (
                <>
                  <button type="button" className="danger" disabled={busyId === p.id} onClick={() => void remove(p)}>
                    Confirm delete
                  </button>
                  <button type="button" onClick={() => setDeleting(null)}>
                    Cancel
                  </button>
                </>
              ) : (
                <button type="button" onClick={() => setDeleting(p.id)}>
                  Delete
                </button>
              )}
            </div>
            )}
          </li>
          );
        })}
      </ul>
    </section>
  );
}

function ProviderForm({
  provider,
  onCancel,
  onSaved,
}: {
  provider: Provider | null;
  onCancel: () => void;
  onSaved: (id: string) => void;
}) {
  const [name, setName] = useState(provider?.name ?? "");
  const [baseUrl, setBaseUrl] = useState(provider?.baseUrl ?? "");
  const [model, setModel] = useState(provider?.model ?? "");
  const [keyInput, setKeyInput] = useState("");
  // keep: leave the stored key; replace: send keyInput; clear: send null.
  const [keyAction, setKeyAction] = useState<"keep" | "replace" | "clear">(
    provider?.hasKey ? "keep" : "clear",
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const baseUrlChanged = provider !== null && baseUrl.trim() !== provider.baseUrl;
  // A changed endpoint must not silently reuse the old key: replace or clear is required.
  const keyDecisionMissing = baseUrlChanged && keyAction === "keep";

  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (provider === null) {
      setBusy(true);
      try {
        const saved = await createProvider({
          name: name.trim(),
          baseUrl: baseUrl.trim(),
          model: model.trim(),
          ...(keyInput.length > 0 ? { apiKey: keyInput } : {}),
        });
        setKeyInput("");
        onSaved(saved.id);
      } catch (err) {
        setError(describe(err, "Save failed."));
      } finally {
        setBusy(false);
      }
      return;
    }
    if (keyDecisionMissing) {
      setError("The endpoint changed. Replace or clear the key before saving.");
      return;
    }
    if (keyAction === "replace" && keyInput.length === 0) {
      setError("Enter the new key, or choose Clear key.");
      return;
    }
    const body: ProviderInput = { name: name.trim(), baseUrl: baseUrl.trim(), model: model.trim() };
    if (keyAction === "replace") body.apiKey = keyInput;
    if (keyAction === "clear") body.apiKey = null;
    setBusy(true);
    try {
      const saved = await updateProvider(provider.id, body);
      setKeyInput("");
      onSaved(saved.id);
    } catch (err) {
      setError(describe(err, "Save failed."));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="form">
      <label>
        Name
        <input value={name} onChange={(e) => setName(e.target.value)} required />
      </label>
      <label>
        Base URL
        <input type="url" value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} required />
      </label>
      <label>
        Model
        <input value={model} onChange={(e) => setModel(e.target.value)} required />
      </label>

      {provider === null ? (
        <label>
          API key (optional)
          <input
            type="password"
            autoComplete="new-password"
            value={keyInput}
            onChange={(e) => setKeyInput(e.target.value)}
          />
        </label>
      ) : (
        <fieldset>
          <legend>API key {provider.hasKey ? "(stored, hidden)" : "(none stored)"}</legend>
          <label>
            <input
              type="radio"
              name="key-action"
              checked={keyAction === "keep"}
              disabled={!provider.hasKey || baseUrlChanged}
              onChange={() => setKeyAction("keep")}
            />
            Keep key
          </label>
          <label>
            <input
              type="radio"
              name="key-action"
              checked={keyAction === "replace"}
              onChange={() => setKeyAction("replace")}
            />
            Replace key
          </label>
          {keyAction === "replace" && (
            <label>
              New API key
              <input
                type="password"
                autoComplete="new-password"
                value={keyInput}
                onChange={(e) => setKeyInput(e.target.value)}
              />
            </label>
          )}
          <label>
            <input
              type="radio"
              name="key-action"
              checked={keyAction === "clear"}
              onChange={() => setKeyAction("clear")}
            />
            Clear key
          </label>
        </fieldset>
      )}

      {keyDecisionMissing && (
        <p className="muted">The base URL changed. Choose Replace key or Clear key to continue.</p>
      )}
      {error && <p role="alert">{error}</p>}

      <div className="actions">
        <button type="submit" disabled={busy || keyDecisionMissing}>
          {busy ? "Saving…" : "Save"}
        </button>
        <button type="button" onClick={onCancel} disabled={busy}>
          Cancel
        </button>
      </div>
    </form>
  );
}

function describe(err: unknown, fallback: string): string {
  if (err instanceof ApiError) {
    // The backend puts its error code in the message.
    switch (err.message) {
      case "duplicate_name": return "Name already used";
      case "provider_in_use": return "Provider is used by an active run";
      case "invalid_baseUrl": return "Base URL must exactly match a configured endpoint";
      case "key_decision_required": return "Replace or clear the key when changing the URL";
      case "not_found": return "Provider no longer exists";
    }
    const field = /^invalid_(\w+)$/.exec(err.message)?.[1];
    if (field) return `Invalid ${field}. Check it and try again.`;
    return `${fallback} (HTTP ${err.status})`;
  }
  return fallback;
}
