import { useState, type FormEvent } from "react";
import { Link, Navigate, useNavigate } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys, useBrand, useConfig, useSession } from "../lib/queries";
import { ErrorNote, Field, Loading, Problem } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";
import { AuthFrame } from "./Login";

const MIN_PASSWORD = 10;

export function Register() {
  usePageTitle("Register");
  const brand = useBrand();
  const config = useConfig();
  const session = useSession();
  const client = useQueryClient();
  const navigate = useNavigate();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [tried, setTried] = useState(false);
  const register = useMutation({
    mutationFn: api.register,
    onSuccess: (user) => {
      client.setQueryData(keys.me, user);
      void navigate("/app", { replace: true });
    },
  });

  if (session.status === "in" && !register.isSuccess) return <Navigate to="/app" replace />;
  if (config.isPending) return <Loading label="Loading" />;
  if (config.isError) return <Problem error={config.error} onRetry={() => void config.refetch()} />;
  if (!config.data.signup_enabled) {
    return (
      <AuthFrame title="Registration is closed">
        <p>This server is not accepting new accounts. If you already have one, <Link to="/login">log in</Link>.</p>
      </AuthFrame>
    );
  }

  const short = password.length < MIN_PASSWORD;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTried(true);
    if (short) return;
    register.mutate({ email, password });
  };
  return (
    <AuthFrame title={`Create your ${brand} account`}>
      <form onSubmit={submit} className="grid gap-4">
        <Field label="Email" type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} />
        <Field
          label="Password"
          type="password"
          autoComplete="new-password"
          required
          hint={`At least ${MIN_PASSWORD} characters.`}
          error={tried && short ? `The password needs ${MIN_PASSWORD} characters or more. It has ${password.length}.` : null}
          value={password}
          onChange={(e) => setPassword(e.target.value)}
        />
        <ErrorNote error={register.error} />
        <button type="submit" className="btn btn-primary" disabled={register.isPending}>
          {register.isPending ? "Creating account…" : "Create account"}
        </button>
      </form>
      <p className="mt-6 text-[0.9375rem]">Already registered? <Link to="/login">Log in</Link></p>
    </AuthFrame>
  );
}
