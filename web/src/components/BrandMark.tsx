/** The mark: three lines of text, one passage highlighted. Decorative; the name beside it carries the meaning. */
export function BrandMark({ size = 24 }: { size?: number }) {
  return (
    <svg viewBox="0 0 32 32" width={size} height={size} aria-hidden="true" focusable="false" className="shrink-0">
      <rect width="32" height="32" rx="7" className="fill-ink" />
      <rect x="6" y="6.5" width="20" height="3.5" rx="1.75" className="fill-paper" />
      <rect x="14" y="11.5" width="13" height="9" rx="2" className="fill-(--attr-0-tint)" />
      <rect x="6" y="14.25" width="6" height="3.5" rx="1.75" className="fill-paper" />
      <rect x="16.25" y="14.25" width="8.5" height="3.5" rx="1.75" className="fill-ink" />
      <rect x="6" y="22" width="13" height="3.5" rx="1.75" className="fill-paper" />
    </svg>
  );
}
