import React from "react";
import { LogoMark } from "../components/Icons";
import { IS_LOCAL } from "../lib/config";
import "./LoginPage.css";

interface LoginPageProps {
  requireInviteCode: boolean;
  inviteCode: string;
  authError: string | null;
  onInviteCodeChange: (value: string) => void;
  onLogin: () => Promise<void>;
}

type LandingMode = "landing" | "invite";

export function LoginPage({
  requireInviteCode,
  inviteCode,
  authError,
  onInviteCodeChange,
  onLogin,
}: LoginPageProps) {
  const [mode, setMode] = React.useState<LandingMode>("landing");
  const [validationError, setValidationError] = React.useState<string | null>(null);

  const handleSignup = React.useCallback(async () => {
    if (requireInviteCode && !inviteCode.trim()) {
      setValidationError("Please enter your invite code.");
      return;
    }
    setValidationError(null);
    await onLogin();
  }, [inviteCode, onLogin, requireInviteCode]);

  // Existing registered users bypass invite code validation entirely.
  // The backend register_user call is idempotent for already-registered principals.
  const handleSignin = React.useCallback(async () => {
    setValidationError(null);
    await onLogin();
  }, [onLogin]);

  const handleInviteCodeClick = () => {
    setMode("invite");
    setValidationError(null);
  };

  const handleBack = () => {
    setMode("landing");
    setValidationError(null);
    onInviteCodeChange("");
  };

  const error = validationError ?? authError;

  if (mode === "invite") {
    return (
      <div className="login-page">
        <div className="login-bg" />
        <div className="login-grid" />
        <div className="login-content">
          <div className="login-logo animate-in stagger-1">
            <LogoMark width={44} height={44} />
          </div>

          <h1 className="login-title animate-in stagger-2">Enter Invite Code</h1>

          <p className="login-subtitle animate-in stagger-3">
            Enter your invite code, then authenticate
            <br />
            with Internet Identity.
          </p>

          <div className="login-invite-form animate-in stagger-3">
            <input
              className="form-input login-invite-input"
              value={inviteCode}
              onChange={(e) => onInviteCodeChange(e.target.value)}
              placeholder="XXXX-XXXX-XXXX"
              autoComplete="off"
              autoFocus
              aria-label="Invite code"
              onKeyDown={(e) => e.key === "Enter" && handleSignup()}
            />
          </div>

          {error && <p className="login-error animate-in stagger-4">{error}</p>}

          <div className="login-actions animate-in stagger-4">
            <button className="login-btn login-btn--primary" onClick={handleSignup}>
              Continue with Internet Identity
            </button>
          </div>

          <button className="login-back-btn animate-in stagger-5" onClick={handleBack}>
            ← Back
          </button>

          <p className="login-footer animate-in stagger-6">
            Powered by ICP · Passkeys &amp; WebAuthn
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="login-page">
      <div className="login-bg" />
      <div className="login-grid" />

      <div className="login-content">
        <div className="login-logo animate-in stagger-1">
          <LogoMark width={44} height={44} />
        </div>

        {!IS_LOCAL && (
          <div className="login-badge animate-in stagger-2">Private Beta</div>
        )}

        <h1 className="login-title animate-in stagger-2">Agent Wallet</h1>

        <p className="login-subtitle animate-in stagger-3">
          Secure custody and policy engine for autonomous EVM agents
          <br />
          on the Internet Computer.
        </p>

        {authError && <p className="login-error animate-in stagger-4">{authError}</p>}

        <div className="login-actions animate-in stagger-4">
          {IS_LOCAL ? (
            <button className="login-btn login-btn--primary" onClick={handleSignin}>
              <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
                <circle cx="10" cy="10" r="9" stroke="currentColor" strokeWidth="1.5" />
                <circle cx="10" cy="8" r="3" stroke="currentColor" strokeWidth="1.5" />
                <path
                  d="M4.5 16c0-3 2.5-5 5.5-5s5.5 2 5.5 5"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  strokeLinecap="round"
                />
              </svg>
              Sign in with Internet Identity
            </button>
          ) : (
            <>
              <button className="login-btn login-btn--primary" onClick={handleInviteCodeClick}>
                I have an invite code
              </button>
              <a className="login-btn login-btn--ghost" href="#waitlist">
                Join Waitlist
              </a>
            </>
          )}
        </div>

        {!IS_LOCAL && (
          <p className="login-existing animate-in stagger-5">
            Already signed up?{" "}
            <button className="login-link-btn" onClick={handleSignin}>
              Sign in
            </button>
          </p>
        )}

        <p className="login-footer animate-in stagger-6">
          Powered by ICP · Passkeys &amp; WebAuthn
        </p>
      </div>
    </div>
  );
}
