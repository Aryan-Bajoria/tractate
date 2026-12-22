import { useEffect } from "react";
import { useBrand } from "./queries";

export function usePageTitle(title: string): void {
  const brand = useBrand();
  useEffect(() => {
    document.title = `${title} · ${brand}`;
  }, [title, brand]);
}
