import { useState, type FormEvent } from "react";
import { Link, Navigate, useLocation, useNavigate } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys, useBrand, useSession } from "../lib/queries";
import { ErrorNote, Field } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";

export function AuthFrame({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="mx-auto w-full max-w-[26rem] px-4 pt-10 sm:pt-16">
      <h1 className="mb-6 text-2xl">{title}</h1>
      {children}
    </div>
  );
}

export function Login() {
  usePageTitle("Log in");
  const brand = useBrand();
  const session = useSession();
  const client = useQueryClient();
  const navigate = useNavigate();
  const from = (useLocation().state as { from?: string } | null)?.from ?? "/app";
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const login = useMutation({
    mutationFn: api.login,
    onSuccess: (user) => {
      client.setQueryData(keys.me, user);
      void navigate(from, { replace: true });
    },
  });
  if (session.status === "in" && !login.isSuccess) return <Navigate to="/app" replace />;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    login.mutate({ email, password });
  };
  return (
    <AuthFrame title={`Log in to ${brand}`}>
      <form onSubmit={submit} className="grid gap-4">
        <Field label="Email" type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
        <Field label="Password" type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />
        <ErrorNote error={login.error} />
        <button type="submit" className="btn btn-primary" disabled={login.isPending}>
          {login.isPending ? "Logging in…" : "Log in"}
        </button>
      </form>
      <p className="mt-6 text-[0.9375rem]">No account yet? <Link to="/register">Register</Link></p>
    </AuthFrame>
  );
}
