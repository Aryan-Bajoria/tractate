import { lazy, Suspense } from "react";
import { Navigate, Outlet, Route, Routes, useLocation } from "react-router";
import { ACCOUNT_PATH, AcceptUpdates } from "./components/AcceptUpdates";
import { Shell } from "./components/Shell";
import { Loading, Problem } from "./components/ui";
import { useConfig, useSession } from "./lib/queries";
import { Landing } from "./pages/landing/Landing";
import { Login } from "./pages/Login";
import { Register } from "./pages/Register";
import { Papers } from "./pages/Papers";
import { NewPaper } from "./pages/NewPaper";
import { SettingsModels } from "./pages/SettingsModels";
import { SettingsAccount } from "./pages/SettingsAccount";
import { Legal } from "./pages/Legal";
import { Unsubscribe } from "./pages/Unsubscribe";
import { NotFound } from "./pages/NotFound";

const Workspace = lazy(() => import("./pages/workspace/Workspace"));

function RequireAuth() {
  const session = useSession();
  const location = useLocation();
  if (session.status === "loading") return <Loading label="Checking your session" />;
  if (session.status === "error") return <Problem error={session.error} onRetry={session.retry} />;
  if (session.status === "out") return <Navigate to="/login" replace state={{ from: location.pathname }} />;
  return (
    <>
      <Outlet />
      {session.user.must_accept.length > 0 && location.pathname !== ACCOUNT_PATH && (
        <AcceptUpdates documents={session.user.must_accept} />
      )}
    </>
  );
}

function Home() {
  const session = useSession();
  if (session.status === "loading") return <Loading label="Checking your session" />;
  return session.status === "in" ? <Navigate to="/app" replace /> : <Landing />;
}

export function App() {
  // The product name and the cookie rules come from the server; wait for them so neither appears late.
  if (useConfig().isPending) return <Loading label="Loading" />;
  return (
    <Routes>
      <Route element={<Shell />}>
        <Route path="/" element={<Home />} />
        <Route path="/index.html" element={<Home />} />
        <Route path="/login" element={<Login />} />
        <Route path="/register" element={<Register />} />
        <Route path="/legal/:slug" element={<Legal />} />
        <Route path="/unsubscribe" element={<Unsubscribe />} />
        <Route element={<RequireAuth />}>
          <Route path="/app" element={<Papers />} />
          <Route path="/app/new" element={<NewPaper />} />
          <Route path="/app/settings/models" element={<SettingsModels />} />
          <Route path={ACCOUNT_PATH} element={<SettingsAccount />} />
          <Route
            path="/app/p/:id"
            element={<Suspense fallback={<Loading label="Opening the workspace" />}><Workspace /></Suspense>}
          />
        </Route>
        <Route path="*" element={<NotFound />} />
      </Route>
    </Routes>
  );
}
