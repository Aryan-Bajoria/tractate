const number = new Intl.NumberFormat();
const dateTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const time = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" });

export const formatNumber = (n: number): string => number.format(n);

function parse(ts: string): Date | null {
  const d = new Date(ts);
  return Number.isNaN(d.getTime()) ? null : d;
}

export const formatDateTime = (ts: string): string => {
  const d = parse(ts);
  return d ? dateTime.format(d) : ts;
};

export const formatTime = (ts: string): string => {
  const d = parse(ts);
  return d ? time.format(d) : ts;
};

export function excerpt(text: string, max: number): string {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length <= max ? flat : `${flat.slice(0, max).replace(/\s+\S*$/, "")}…`;
}

const list = new Intl.ListFormat("en-GB", { type: "conjunction" });
/** "a", "a and b", "a, b and c". */
export const joinList = (items: string[]): string => list.format(items);
