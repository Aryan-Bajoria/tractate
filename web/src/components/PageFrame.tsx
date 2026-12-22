import type { ReactNode } from "react";

/** The heading row and width shared by the list and settings pages. */
export function PageFrame({ title, action, narrow, children }: {
  title: string; action?: ReactNode; narrow?: boolean; children: ReactNode;
}) {
  return (
    <div className={`mx-auto w-full px-4 pt-8 sm:px-6 ${narrow ? "max-w-[44rem]" : "max-w-[62rem]"}`}>
      <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-[1.6rem]">{title}</h1>
        {action}
      </div>
      {children}
    </div>
  );
}
