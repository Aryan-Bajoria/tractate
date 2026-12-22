import { Link } from "react-router";
import { usePageTitle } from "../lib/pageTitle";

export function NotFound() {
  usePageTitle("Page not found");
  return (
    <div className="mx-auto w-full max-w-xl px-4 pt-16">
      <h1 className="text-2xl">Page not found</h1>
      <p className="mt-3">There is nothing at this address. <Link to="/">Go to the start page</Link></p>
    </div>
  );
}
