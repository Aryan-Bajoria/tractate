import { lazy, Suspense } from "react";
import { Navigate, Outlet, Route, Routes, useLocation } from "react-router";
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
import { Notice } from "./pages/Notice";
import { NotFound } from "./pages/NotFound";

const Workspace = lazy(() => import("./pages/workspace/Workspace"));

function RequireAuth() {
  const session = useSession();
  const location = useLocation();
  if (session.status === "loading") return <Loading label="Checking your session" />;
  if (session.status === "error") return <Problem error={session.error} onRetry={session.retry} />;
  if (session.status === "out") return <Navigate to="/login" replace state={{ from: location.pathname }} />;
  return <Outlet />;
}

function Home() {
  const session = useSession();
  if (session.status === "loading") return <Loading label="Checking your session" />;
  return session.status === "in" ? <Navigate to="/app" replace /> : <Landing />;
}

export function App() {
  // The product name comes from the server; wait for it so it does not appear late.
  if (useConfig().isPending) return <Loading label="Loading" />;
  return (
    <Routes>
      <Route element={<Shell />}>
        <Route path="/" element={<Home />} />
        <Route path="/index.html" element={<Home />} />
        <Route path="/login" element={<Login />} />
        <Route path="/register" element={<Register />} />
        <Route path="/about" element={<Notice name="about" />} />
        <Route path="/licenses" element={<Notice name="licenses" />} />
        <Route element={<RequireAuth />}>
          <Route path="/app" element={<Papers />} />
          <Route path="/app/new" element={<NewPaper />} />
          <Route path="/app/settings/models" element={<SettingsModels />} />
          <Route path="/app/settings/account" element={<SettingsAccount />} />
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
