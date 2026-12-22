import { useState, type FormEvent } from "react";
import { Link, Navigate, useNavigate } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys, useBrand, useConfig, useSession } from "../lib/queries";
import { Check, ErrorNote, Field, Loading, Problem } from "../components/ui";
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
  const [terms, setTerms] = useState(false);
  const [age, setAge] = useState(false);
  const [marketing, setMarketing] = useState(false);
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
  const missing = !terms || !age;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTried(true);
    if (short || missing) return;
    register.mutate({ email, password, accept_terms: terms, confirm_age: age, marketing_opt_in: marketing });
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
        <fieldset className="grid gap-3">
          <legend className="mb-2 text-[0.9375rem] font-[560]">Required</legend>
          <Check checked={terms} onChange={(e) => setTerms(e.target.checked)} aria-invalid={tried && !terms ? true : undefined}>
            I agree to the <Link to="/legal/terms" target="_blank">Terms of Service</Link> and{" "}
            <Link to="/legal/privacy" target="_blank">Privacy Policy</Link> <span className="text-sm text-ink-2">(links open in a new tab)</span>
          </Check>
          <Check checked={age} onChange={(e) => setAge(e.target.checked)} aria-invalid={tried && !age ? true : undefined}>
            I am {config.data.minimum_age} or older
          </Check>
          {tried && missing && (
            <p role="alert" className="text-sm font-[560] text-danger">Tick both boxes above to create an account.</p>
          )}
        </fieldset>
        <fieldset className="grid gap-3 border-t border-rule pt-4">
          <legend className="float-left mb-2 w-full text-[0.9375rem] font-[560]">Optional</legend>
          <Check checked={marketing} onChange={(e) => setMarketing(e.target.checked)} hint="You can unsubscribe at any time.">
            Email me product updates
          </Check>
        </fieldset>
        <ErrorNote error={register.error} />
        <button type="submit" className="btn btn-primary" disabled={register.isPending}>
          {register.isPending ? "Creating account…" : "Create account"}
        </button>
      </form>
      <p className="mt-6 text-[0.9375rem]">Already registered? <Link to="/login">Log in</Link></p>
    </AuthFrame>
  );
}
