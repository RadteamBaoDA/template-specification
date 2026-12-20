import { useCallback, useEffect, useState, type FormEvent } from "react";
import { ApiError, UNAUTHORIZED_EVENT, listProviders, login, type Provider } from "./api";
import { Admin } from "./Admin";
import { Chat } from "./Chat";
import { Providers } from "./Providers";

type View = "chat" | "providers" | "achl-admin";

export function App() {
  const [authed, setAuthed] = useState<boolean | null>(null);
  const [view, setView] = useState<View>("chat");
  const [providers, setProviders] = useState<Provider[]>([]);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selectedProviderId, setSelectedProviderId] = useState<string | null>(null);

  const loadProviders = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const list = await listProviders();
      setProviders(list);
      setAuthed(true);
      setSelectedProviderId((cur) => (cur && list.some((p) => p.id === cur) ? cur : (list[0]?.id ?? null)));
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        setAuthed(false);
      } else {
        setLoadError(err instanceof Error ? err.message : "Could not load providers.");
      }
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadProviders();
    const onUnauthorized = () => setAuthed(false);
    window.addEventListener(UNAUTHORIZED_EVENT, onUnauthorized);
    return () => window.removeEventListener(UNAUTHORIZED_EVENT, onUnauthorized);
  }, [loadProviders]);

  if (authed === null)
    return (
      <main className="shell">
        {loadError ? (
          <>
            <p role="alert">{loadError}</p>
            <button type="button" onClick={() => void loadProviders()}>Retry</button>
          </>
        ) : (
          <p role="status">Loading…</p>
        )}
      </main>
    );
  if (!authed) return <LoginScreen onLoggedIn={() => void loadProviders()} />;

  return (
    <div className="shell">
      <header className="topbar">
        <h1>Agent sample</h1>
        <nav aria-label="Main">
          <button type="button" aria-current={view === "chat" ? "page" : undefined} onClick={() => setView("chat")}>
            Chat
          </button>
          <button
            type="button"
            aria-current={view === "providers" ? "page" : undefined}
            onClick={() => setView("providers")}
          >
            Providers
          </button>
          <button
            type="button"
            aria-current={view === "achl-admin" ? "page" : undefined}
            onClick={() => setView("achl-admin")}
          >
            ACHL admin
          </button>
        </nav>
      </header>
      {view === "achl-admin" ? (
        <Admin />
      ) : view === "chat" ? (
        <Chat
          providers={providers}
          selectedProviderId={selectedProviderId}
          onSelectProvider={setSelectedProviderId}
          onOpenProviders={() => setView("providers")}
        />
      ) : (
        <Providers
          providers={providers}
          loading={loading}
          loadError={loadError}
          onReload={() => void loadProviders()}
          onSaved={(id) => {
            setSelectedProviderId(id);
            void loadProviders();
            setView("chat");
          }}
        />
      )}
    </div>
  );
}

function LoginScreen({ onLoggedIn }: { onLoggedIn: () => void }) {
  const [token, setToken] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await login(token);
      setToken("");
      onLoggedIn();
    } catch {
      setError("Sign-in failed. Check the operator credential.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="login">
      <h1>Sign in</h1>
      <form onSubmit={submit}>
        <label>
          Operator credential
          <input
            type="password"
            autoComplete="current-password"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            required
          />
        </label>
        <button type="submit" disabled={busy || token.length === 0}>
          {busy ? "Signing in…" : "Sign in"}
        </button>
        {error && <p role="alert">{error}</p>}
      </form>
    </main>
  );
}
