import logo from "../assets/logo.png";
import { useHub } from "../lib/hub";
import { SideNav, type NavGroup } from "../shell/SideNav";
import { AccountIcon, ConnectIcon, DevicesIcon, DisplaysIcon, HomeIcon, SettingsIcon } from "./Icons";

/** "details" (figures and log) is reached from Help and Settings, not the sidebar. */
export type Page = "home" | "details" | "connect" | "devices" | "displays" | "account" | "settings";

/** The pages in sidebar order (the View menu and Ctrl+1… use it too). */
export const PAGES: { page: Exclude<Page, "details">; label: string; group: string }[] = [
  { page: "home", label: "Home", group: "Screens" },
  { page: "devices", label: "My devices", group: "Screens" },
  { page: "connect", label: "View a computer", group: "Screens" },
  { page: "displays", label: "Displays", group: "Screens" },
  { page: "account", label: "Account", group: "App" },
  { page: "settings", label: "Settings", group: "App" },
];

const ICONS: Record<Exclude<Page, "details">, (p: { size?: number }) => React.ReactElement> = {
  home: HomeIcon,
  connect: ConnectIcon,
  devices: DevicesIcon,
  displays: DisplaysIcon,
  account: AccountIcon,
  settings: SettingsIcon,
};

export function Sidebar({ page, onNavigate }: { page: Page; onNavigate: (p: Page) => void }) {
  const hub = useHub();
  const groups: NavGroup<Page>[] = [];
  for (const p of PAGES) {
    let g = groups.find((x) => x.title === p.group);
    if (!g) groups.push((g = { title: p.group, items: [] }));
    g.items.push({ page: p.page, label: p.label, Icon: ICONS[p.page] });
  }
  const n = hub?.sessions.length ?? 0;
  const state = !hub ? "…" : !hub.running ? "Sharing is off" : n === 0 ? "Ready to connect" : n === 1 ? "1 screen connected" : `${n} screens connected`;
  return (
    <SideNav
      appName="DeskSpan"
      logo={logo}
      groups={groups}
      page={page}
      onNavigate={onNavigate}
      foot={
        <>
          <span className={hub?.running ? "dot on" : "dot"} />
          <span className="ellipsis">{state}</span>
        </>
      }
    />
  );
}
