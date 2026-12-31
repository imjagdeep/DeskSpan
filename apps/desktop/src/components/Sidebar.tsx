import logo from "../assets/logo.png";
import { useHub } from "../lib/hub";
import { SideNav, type NavGroup } from "../shell/SideNav";
import { AccountIcon, ConnectIcon, DevicesIcon, DisplaysIcon, OrganizeIcon, SettingsIcon, ShareIcon } from "./Icons";

export type Page = "matrix" | "share" | "connect" | "devices" | "displays" | "account" | "settings";

/** The pages in sidebar order (the View menu and Ctrl+1… use it too). */
export const PAGES: { page: Page; label: string; group: string }[] = [
  { page: "matrix", label: "Device Matrix", group: "Screens" },
  { page: "share", label: "Share screen", group: "Screens" },
  { page: "connect", label: "Connect", group: "Screens" },
  { page: "devices", label: "Paired devices", group: "Screens" },
  { page: "displays", label: "Displays", group: "Screens" },
  { page: "account", label: "Account", group: "App" },
  { page: "settings", label: "Settings", group: "App" },
];

const ICONS: Record<Page, (p: { size?: number }) => React.ReactElement> = {
  matrix: OrganizeIcon,
  share: ShareIcon,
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
  const state = !hub ? "…" : !hub.running ? "Not sharing" : n === 0 ? "Sharing · no screens yet" : n === 1 ? "Sharing · 1 screen" : `Sharing · ${n} screens`;
  return (
    <SideNav
      appName="DeskSpan"
      logo={logo}
      groups={groups}
      page={page}
      onNavigate={onNavigate}
      footTitle={hub?.running ? "Receivers on your network can connect" : undefined}
      foot={
        <>
          <span className={hub?.running ? "dot on" : "dot"} />
          <span className="ellipsis">{state}</span>
        </>
      }
    />
  );
}
