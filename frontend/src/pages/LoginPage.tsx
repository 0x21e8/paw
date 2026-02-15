import React from "react";
import { LogoMark } from "../components/Icons";
import "./LoginPage.css";

interface LoginPageProps {
  requireInviteCode: boolean;
  inviteCode: string;
  authError: string | null;
  onInviteCodeChange: (value: string) => void;
  onLogin: () => Promise<void>;
}

export function LoginPage({
  requireInviteCode,
  inviteCode,
  authError,
  onInviteCodeChange,
  onLogin,
}: LoginPageProps) {
  const [validationError, setValidationError] = React.useState<string | null>(null);

  const handleLogin = React.useCallback(async () => {
    if (requireInviteCode && !inviteCode.trim()) {
      setValidationError("Invite code is required.");
      return;
    }
    setValidationError(null);
    await onLogin();
  }, [inviteCode, onLogin, requireInviteCode]);

  return (
    <div className="login-page">
      {/* Gradient mesh background */}
      <div className="login-bg" />

      <div className="login-card animate-in">
        <div className="login-logo">
          <LogoMark width={48} height={48} />
        </div>

        <h1 className="login-title">Agent Wallet</h1>
        <p className="login-subtitle">
          {requireInviteCode
            ? "Enter your signup invite code, then continue with Internet Identity."
            : "Secure custody and policy engine for autonomous EVM agents on the Internet Computer."}
        </p>

        {requireInviteCode && (
          <div style={{ width: "100%", marginBottom: "var(--space-5)" }}>
            <input
              className="form-input"
              value={inviteCode}
              onChange={(event) => onInviteCodeChange(event.target.value)}
              placeholder="Invite code"
              autoComplete="off"
              aria-label="Invite code"
            />
          </div>
        )}

        {(validationError || authError) && (
          <p style={{ color: "var(--danger)", marginBottom: "var(--space-4)", fontSize: "var(--text-sm)" }}>
            {validationError ?? authError}
          </p>
        )}

        <button className="login-btn" onClick={handleLogin}>
          <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
            <circle cx="10" cy="10" r="9" stroke="currentColor" strokeWidth="1.5" />
            <circle cx="10" cy="8" r="3" stroke="currentColor" strokeWidth="1.5" />
            <path d="M4.5 16c0-3 2.5-5 5.5-5s5.5 2 5.5 5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
          </svg>
          Sign in with Internet Identity
        </button>

        <p className="login-footer">
          Powered by ICP &middot; Passkeys &amp; WebAuthn
        </p>
      </div>

      {/* Decorative grid lines */}
      <div className="login-grid" />
    </div>
  );
}
