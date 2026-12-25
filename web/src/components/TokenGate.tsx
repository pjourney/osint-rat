import { useState, type FormEvent } from "react";

type Props = {
  bind: string;
  onSubmit: (token: string) => void;
};

/** In-memory Bearer token entry for non-loopback deployments (never persisted). */
export function TokenGate({ bind, onSubmit }: Props) {
  const [token, setToken] = useState("");
  const [error, setError] = useState<string | null>(null);

  function submit(event: FormEvent) {
    event.preventDefault();
    const trimmed = token.trim();
    if (!trimmed) {
      setError("Bearer token is required.");
      return;
    }
    setError(null);
    onSubmit(trimmed);
  }

  return (
    <div
      className="flex h-full items-center justify-center p-6"
      data-testid="token-gate"
      style={{ background: "var(--bg-0)" }}
    >
      <form
        onSubmit={submit}
        className="w-full max-w-md rounded-[3px] border px-5 py-6"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div
          className="text-[10px] uppercase tracking-[0.16em]"
          style={{ color: "var(--text-faint)" }}
        >
          Authentication required
        </div>
        <h1 className="mt-2 text-[18px] font-semibold">Enter API Bearer token</h1>
        <p className="mt-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
          This server is not disclosing a bootstrap token (non-loopback bind). Paste the
          Bearer token printed by <span className="mono">bastion serve</span> /{" "}
          <span className="mono">bastion ui</span>. It stays in memory only.
        </p>
        <p className="mono mt-2 text-[11px]" style={{ color: "var(--text-faint)" }}>
          {bind}
        </p>
        <label className="mt-4 block text-[11px]" style={{ color: "var(--text-muted)" }}>
          Bearer token
          <input
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={token}
            onChange={(event) => setToken(event.target.value)}
            className="mono mt-1 w-full rounded-[3px] border bg-transparent px-3 py-2 text-[12px] outline-none"
            style={{ borderColor: "var(--border)", background: "var(--bg-2)" }}
            data-testid="token-input"
          />
        </label>
        {error && (
          <div className="mt-2 text-[11px]" style={{ color: "var(--danger)" }}>
            {error}
          </div>
        )}
        <button
          type="submit"
          className="mt-4 w-full rounded-[3px] border px-3 py-2 text-[12px] font-medium"
          style={{
            borderColor: "rgba(45,114,210,0.45)",
            background: "var(--accent-soft)",
            color: "var(--text)",
          }}
          data-testid="token-submit"
        >
          Connect
        </button>
      </form>
    </div>
  );
}
