import React from "react";
import { BrowserRouter, Navigate, Route, Routes } from "react-router-dom";
import { WalletProvider, useWallet } from "./lib/AuthContext";
import { LoginPage } from "./pages/LoginPage";
import { AppShell } from "./components/AppShell";
import { DashboardPage } from "./pages/DashboardPage";
import { PoliciesPage } from "./pages/PoliciesPage";
import { WalletsPage } from "./pages/WalletsPage";
import { ApprovalsPage } from "./pages/ApprovalsPage";
import { ApprovalDetailsPage } from "./pages/ApprovalDetailsPage";
import { AuditPage } from "./pages/AuditPage";

export function AuthGate() {
  const {
    authError,
    inviteCode,
    isAuthenticated,
    isInitializing,
    isSignupInviteRequired,
    login,
    setInviteCode,
  } = useWallet();

  if (isInitializing) {
    return (
      <div style={{
        minHeight: "100dvh",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        background: "var(--bg-root)",
      }}>
        <div style={{
          width: 32,
          height: 32,
          border: "2px solid var(--border-default)",
          borderTopColor: "var(--accent)",
          borderRadius: "50%",
          animation: "spin 0.8s linear infinite",
        }} />
        <style>{`@keyframes spin { to { transform: rotate(360deg); } }`}</style>
      </div>
    );
  }

  if (!isAuthenticated) {
    return (
      <LoginPage
        requireInviteCode={isSignupInviteRequired}
        inviteCode={inviteCode}
        authError={authError}
        onInviteCodeChange={setInviteCode}
        onLogin={login}
      />
    );
  }

  return (
    <Routes>
      <Route element={<AppShell />}>
        <Route index element={<DashboardPage />} />
        <Route path="wallets" element={<WalletsPage />} />
        <Route path="requests" element={<Navigate to="/approvals" replace />} />
        <Route path="policies" element={<PoliciesPage />} />
        <Route path="approvals" element={<ApprovalsPage />} />
        <Route path="approvals/:requestId" element={<ApprovalDetailsPage />} />
        <Route path="audit" element={<AuditPage />} />
      </Route>
    </Routes>
  );
}

export function App() {
  return (
    <BrowserRouter>
      <WalletProvider>
        <AuthGate />
      </WalletProvider>
    </BrowserRouter>
  );
}
