import { useEffect, useRef, useState } from "react";
import { Link } from "react-router";
import { analyticsScript, loadAnalytics, needsChoice, readChoice, storeChoice, type CookieChoice } from "../lib/consent";
import { useConfig } from "../lib/queries";

/** A bar above the page, in the normal flow so it never covers content. `reopen` changes when the footer link is used. */
export function CookieNotice({ reopen }: { reopen: number }) {
  const config = useConfig().data;
  const [stored, setStored] = useState(readChoice);
  const [reopened, setReopened] = useState(0);
  const bar = useRef<HTMLElement>(null);
  const analytics = config ? analyticsScript(config) : null;

  useEffect(() => {
    if (analytics && stored?.choice === "analytics") loadAnalytics(analytics);
  }, [analytics, stored]);
  // The footer link is at the other end of the page, so bring the reopened bar into view and focus.
  useEffect(() => {
    if (reopen > 0) bar.current?.focus();
  }, [reopen]);

  if (!config || (!needsChoice(config, stored) && reopen === reopened)) return null;

  const choose = (choice: CookieChoice) => {
    setStored(storeChoice(choice));
    setReopened(reopen);
    document.getElementById("main")?.focus();
  };
  return (
    <section ref={bar} tabIndex={-1} aria-label="Cookies" className="border-b border-rule bg-paper px-4 py-3 text-[0.9375rem] sm:px-6">
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <div className="grid max-w-[68ch] gap-1">
          {analytics ? (
            <p>
              This site uses one essential cookie to keep you signed in. With your permission it also loads an
              analytics script. Nothing optional loads until you choose. <Link to="/legal/cookies">Cookie policy</Link>
            </p>
          ) : (
            <p>
              This site uses one essential cookie to keep you signed in. It loads no analytics or advertising scripts.{" "}
              <Link to="/legal/cookies">Cookie policy</Link>
            </p>
          )}
          {analytics && stored && stored.choice !== "acknowledged" && (
            <p className="text-sm text-ink-2">
              Current choice: {stored.choice === "analytics" ? "analytics allowed" : "essential only"}. Turning analytics
              off takes full effect when the page is next loaded.
            </p>
          )}
        </div>
        {analytics ? (
          <div className="flex flex-wrap gap-2">
            <button type="button" className="btn" onClick={() => choose("essential")}>Essential only</button>
            <button type="button" className="btn" onClick={() => choose("analytics")}>Allow analytics</button>
          </div>
        ) : (
          <button type="button" className="btn" onClick={() => choose("acknowledged")}>OK</button>
        )}
      </div>
    </section>
  );
}
