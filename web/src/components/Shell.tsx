import { useEffect, useRef, useState } from "react";
import { Link, NavLink, Outlet, useLocation, useMatch } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys, useBrand, useConfig, useSession, useSignOut } from "../lib/queries";
import { analyticsScript } from "../lib/consent";
import { BrandMark } from "./BrandMark";
import { CookieNotice } from "./CookieNotice";

const navClass = ({ isActive }: { isActive: boolean }) =>
  `flex min-h-9 items-center rounded-[0.3rem] px-2 no-underline ${
    isActive ? "font-[650] text-ink underline decoration-2 underline-offset-[0.35em]" : "font-[480] text-ink hover:bg-sunk"
  }`;

function Header() {
  const brand = useBrand();
  const session = useSession();
  const logout = useSignOut();
  const signedIn = session.status === "in";
  return (
    <header className="border-b border-rule bg-paper">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 px-4 py-1.5 sm:px-6">
        <Link to={signedIn ? "/app" : "/"} className="mr-auto flex min-h-9 items-center gap-2 text-[1.0625rem] font-[650] text-ink no-underline">
          <BrandMark />
          {brand}
        </Link>
        <nav aria-label="Main" className="flex flex-wrap items-center gap-x-1 text-[0.9375rem]">
          {signedIn ? (
            <>
              <NavLink to="/app" end className={navClass}>Papers</NavLink>
              <NavLink to="/app/settings/models" className={navClass}>Models</NavLink>
              <NavLink to="/app/settings/account" className={navClass}>Account</NavLink>
              <button type="button" className="flex min-h-9 items-center rounded-[0.3rem] px-2 font-[480] hover:bg-sunk" disabled={logout.isPending} onClick={() => logout.mutate()}>
                Sign out
              </button>
            </>
          ) : session.status === "out" && (
            <>
              <NavLink to="/login" className={navClass}>Log in</NavLink>
              <NavLink to="/register" className={navClass}>Register</NavLink>
            </>
          )}
        </nav>
      </div>
    </header>
  );
}

function Footer({ onCookieSettings }: { onCookieSettings: () => void }) {
  const config = useConfig().data;
  const legal = useQuery({ queryKey: keys.legal, queryFn: api.legal, staleTime: Infinity });
  const operator = config?.operator;
  return (
    <footer className="border-t border-rule bg-paper px-4 py-5 text-sm text-ink-2 sm:px-6">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        <nav aria-label="Legal" className="flex flex-wrap gap-x-4 gap-y-1">
          {legal.data?.map((doc) => (
            <Link key={doc.slug} to={`/legal/${doc.slug}`} className="flex min-h-6 items-center text-ink-2">{doc.title}</Link>
          ))}
          {config && analyticsScript(config) && (
            <button type="button" className="min-h-6 text-ink-2 underline decoration-[0.07em] underline-offset-[0.18em]" onClick={onCookieSettings}>
              Cookie settings
            </button>
          )}
        </nav>
        {(operator?.name || operator?.address || operator?.contact_email) && (
          <address className="ml-auto flex flex-wrap gap-x-3 gap-y-1 not-italic">
            {operator.name && <span>Operated by {operator.name}</span>}
            {operator.address && <span className="whitespace-pre-line">{operator.address}</span>}
            {operator.contact_email && (
              <a href={`mailto:${operator.contact_email}`} className="flex min-h-6 items-center text-ink-2">{operator.contact_email}</a>
            )}
          </address>
        )}
      </div>
    </footer>
  );
}

/** The frame around every page. The workspace gets the whole viewport, with the footer below it. */
export function Shell() {
  const { pathname } = useLocation();
  const fill = useMatch("/app/p/:id") !== null;
  const main = useRef<HTMLElement>(null);
  const first = useRef(true);
  const [cookieSettings, setCookieSettings] = useState(0);
  // After a client-side navigation, show the top of the new page and start keyboard and screen-reader users at its content.
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    window.scrollTo(0, 0);
    main.current?.focus({ preventScroll: true });
  }, [pathname]);
  return (
    <div className="flex min-h-dvh flex-col">
      <a href="#main" className="skip-link">Skip to content</a>
      <CookieNotice reopen={cookieSettings} />
      <div className={`flex flex-col ${fill ? "h-dvh min-h-[34rem]" : "grow"}`}>
        <Header />
        <main id="main" ref={main} tabIndex={-1} className={`flex min-h-0 grow flex-col outline-none ${fill ? "" : "pb-12"}`}>
          <Outlet />
        </main>
      </div>
      <Footer onCookieSettings={() => setCookieSettings((n) => n + 1)} />
    </div>
  );
}
