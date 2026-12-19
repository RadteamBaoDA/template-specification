"""HTTP client for the BE internal API (Task 12 routes). stdlib urllib only."""
import json
import urllib.error
import urllib.parse
import urllib.request

# Harness² runs two phases at once and the BE serialises them (QUEUE_CAP 2): the second request waits for the first, so the
# read timeout is QUEUE_CAP x (TOTAL_MS 15 min + startup, checker and cleanup). Each finished request touches the study lease.
LONG_TIMEOUT = 2400
SHORT_TIMEOUT = 60


class BeError(RuntimeError):
    def __init__(self, status, body=""):
        super().__init__(f"BE returned {status}")
        self.status = status
        self.body = body


class BeClient:
    def __init__(self, base_url, token):
        self.base_url = base_url.rstrip("/")
        self._token = token

    def _call(self, method, path, body=None, *, timeout=SHORT_TIMEOUT):
        data = None if body is None else json.dumps(body).encode("utf-8")
        req = urllib.request.Request(
            self.base_url + path,
            data=data,
            method=method,
            headers={"Authorization": f"Bearer {self._token}",
                     "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                raw = resp.read()
        except urllib.error.HTTPError as exc:
            raise BeError(exc.code, exc.read().decode("utf-8", "replace")[:200]) from None
        return json.loads(raw) if raw else None

    def triggers(self):
        return self._call("GET", "/internal/achl/triggers")

    def create_study(self, study_key):
        return self._call("POST", "/internal/achl/studies", {"studyKey": study_key})

    def patch_study(self, study_id, status, heartbeat=None):
        body = {"status": status}
        if heartbeat is not None:
            body["heartbeat"] = heartbeat
        path = "/internal/achl/studies/" + urllib.parse.quote(study_id, safe="")
        return self._call("PATCH", path, body)

    def rollout(self, study_id, fixture_id, package_draft=None, release_digest=None):
        body = {"studyId": study_id, "fixtureId": fixture_id}
        if package_draft is not None:
            body["packageDraft"] = package_draft
        if release_digest is not None:
            body["releaseDigest"] = release_digest
        return self._call("POST", "/internal/achl/rollouts", body, timeout=LONG_TIMEOUT)

    def editor_session(self, study_id, mission, context_tar_b64):
        body = {"studyId": study_id, "mission": mission, "contextTarB64": context_tar_b64}
        return self._call("POST", "/internal/achl/editor-sessions", body, timeout=LONG_TIMEOUT)

    def fixtures(self, split, family):
        query = urllib.parse.urlencode({"split": split, "family": family})
        return self._call("GET", f"/internal/achl/fixtures?{query}")

    def evaluation(self, body):
        return self._call("POST", "/internal/achl/evaluations", body)

    def candidate(self, body):
        return self._call("POST", "/internal/achl/candidates", body)
