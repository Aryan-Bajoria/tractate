export const tabId = (base: string, id: string) => `${base}-tab-${id}`;
export const panelId = (base: string, id: string) => `${base}-panel-${id}`;

/** Props for the element a tab controls. Hidden panels stay in the DOM so their state survives. */
export function tabPanelProps(base: string, id: string, active: boolean) {
  return { role: "tabpanel", id: panelId(base, id), "aria-labelledby": tabId(base, id), hidden: !active, tabIndex: 0 } as const;
}
