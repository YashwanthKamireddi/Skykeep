import {
  Asterisk,
  MessageCircle,
  PersonStanding,
  Sailboat,
  ShoppingBasket,
  UsersRound,
  Backpack,
  Bookmark,
  BookOpen,
  Briefcase,
  Building2,
  Cake,
  Car,
  CreditCard,
  Gamepad2,
  Gift,
  GraduationCap,
  Heart,
  Laptop,
  Leaf,
  Music,
  PawPrint,
  Pill,
  Plane,
  ShoppingBag,
  ShoppingCart,
  Snowflake,
  Star,
  TrainFront,
  Trophy,
  Umbrella,
  Users,
  Utensils,
  Volleyball,
  Wallet,
  Wine,
  Wrench,
  Calendar,
  Check,
  CalendarDays,
  ChevronRight,
  Dumbbell,
  Flag,
  Folder,
  House,
  Inbox,
  Info,
  Lightbulb,
  List,
  Plus,
  Search,
  Sun,
  type LucideIcon,
  Pin,
  Ruler,
  FileText,
  Banknote,
  Footprints,
  Stethoscope,
  Armchair,
  Landmark,
  Tent,
  Monitor,
  Headphones,
  Carrot,
  Rabbit,
  Fish,
  Package,
  Target,
  CircleDot,
  Medal,
  Droplet,
  Moon,
  Flame,
  Scissors,
  DraftingCompass,
  Braces,
  Square,
  Circle,
  Triangle,
  Diamond,
} from "lucide-react";

/** The icons the app's screens mark things with, by what they mean rather than how drawn. */
export type GlyphName =
  | "today"
  | "scheduled"
  | "all"
  | "flagged"
  | "completed"
  | "list"
  | "bullets"
  | "fitness"
  | "education"
  | "home"
  | "idea"
  | "sun"
  | "folder"
  | "plus"
  | "info"
  | "chevron"
  | "search";


/**
 * Each glyph from one professionally drawn set, on one grid and one stroke — the nearest
 * open equivalents of the SF Symbols Apple's apps use, which cannot be shipped outside
 * Apple's platforms. The hand-drawn paths these replaced read as rough beside Apple's.
 */
const ICONS: Record<GlyphName, { icon: LucideIcon; filled?: boolean }> = {
  today: { icon: Calendar },
  scheduled: { icon: CalendarDays },
  all: { icon: Inbox },
  flagged: { icon: Flag, filled: true },
  completed: { icon: Check },
  list: { icon: List },
  bullets: { icon: List },
  fitness: { icon: Dumbbell },
  education: { icon: BookOpen },
  home: { icon: House },
  idea: { icon: Lightbulb },
  sun: { icon: Sun },
  folder: { icon: Folder },
  plus: { icon: Plus },
  info: { icon: Info },
  chevron: { icon: ChevronRight },
  search: { icon: Search },
};

/**
 * Apple's list icons by family, numbered within each (`shopping1` … `shopping4`): every family
 * the Reminders web app offers (docs/icloud-web/reminders.md, BadgeEmblem). Apple draws them
 * with SF Symbols, which can't be shipped outside its platforms, so each number gets the open
 * glyph nearest its family's meaning, different numbers different glyphs, so two lists with
 * two icons from one family still look apart.
 */
/** Two exclamation marks, as one of Apple's concept icons draws it; no open glyph has it. */
const TwoMarks = ((props: { size?: number }) => (
  <svg width={props.size ?? 16} height={props.size ?? 16} viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    <path d="M5 2.5v7M11 2.5v7" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" />
    <circle cx="5" cy="13" r="1.4" fill="currentColor" />
    <circle cx="11" cy="13" r="1.4" fill="currentColor" />
  </svg>
)) as unknown as LucideIcon;

/**
 * Apple's named list icons (BadgeEmblem), each with the open glyph nearest it, in the order
 * icloud.com's New List lays them out. The names are Apple's (read from icloud.com); the
 * pictures are not, as SF Symbols can't be shipped outside Apple's platforms.
 */
export const EMBLEM_PICKER: [string | null, LucideIcon][] = [
  [null, List], ["bookmarks1", Bookmark], ["bookmarks2", Pin], ["celebration1", Gift], ["celebration2", Cake],
  ["education1", GraduationCap], ["education2", Backpack], ["education3", Ruler], ["education4", FileText],
  ["education5", BookOpen], ["finance1", Wallet], ["finance2", CreditCard],
  ["finance3", Banknote], ["fitness", Dumbbell], ["sport6", Footprints], ["food", Utensils], ["wine", Wine],
  ["health1", Pill], ["health2", Stethoscope], ["lifestyle1", Armchair], ["lifestyle2", House],
  ["location1", Building2], ["location2", Landmark], ["location3", Tent],
  ["media1", Monitor], ["media2", Music], ["media3", Laptop], ["media4", Gamepad2], ["media5", Headphones],
  ["nature1", Leaf], ["nature2", Carrot], ["people1", PersonStanding], ["people2", UsersRound], ["people3", Users],
  ["pet1", PawPrint], ["pet2", Rabbit],
  ["pet3", Fish], ["shopping1", ShoppingBasket], ["shopping2", ShoppingCart], ["shopping3", ShoppingBag],
  ["shopping4", Package], ["sport1", Volleyball], ["sport2", Target], ["sport3", CircleDot], ["sport4", Trophy],
  ["sport5", Medal], ["transport1", TrainFront], ["transport2", Plane],
  ["transport3", Sailboat], ["transport4", Car], ["vacation", Umbrella], ["weather1", Sun], ["weather2", Moon],
  ["weather3", Droplet], ["weather4", Snowflake], ["weather5", Flame], ["work1", Briefcase], ["work2", Wrench],
  ["work3", Scissors], ["work4", DraftingCompass],
  ["work5", Braces], ["concept1", Lightbulb], ["concept2", MessageCircle], ["concept3", TwoMarks],
  ["symbol1", Asterisk], ["symbol2", Square], ["symbol3", Circle], ["symbol4", Triangle], ["symbol5", Diamond],
  ["symbol6", Heart], ["symbol7", Star],
];
const EMBLEM_ICONS = new Map<string, LucideIcon>(
  EMBLEM_PICKER.filter((e): e is [string, LucideIcon] => e[0] !== null),
);
/** A family's own glyph, for a numbered name not in the picker (a newer one of Apple's). */
const EMBLEMS: Record<string, LucideIcon[]> = {
  bookmarks: [Bookmark], celebration: [Gift], education: [GraduationCap], finance: [Wallet], fitness: [Dumbbell],
  sport: [Trophy], food: [Utensils], wine: [Wine], health: [Pill], lifestyle: [House], location: [Building2],
  media: [Monitor], nature: [Leaf], people: [Users], pet: [PawPrint], shopping: [ShoppingBasket],
  transport: [Car], vacation: [Umbrella], weather: [Sun], work: [Briefcase], concept: [Lightbulb], symbol: [Star],
};

/** A list's emoji, when its icon is one: Apple keeps it as `{"Emoji":"🛒"}`. */
function emblemEmoji(emblem: string | null | undefined): string | null {
  if (!emblem || !emblem.trimStart().startsWith("{")) return null;
  try {
    const emoji = (JSON.parse(emblem) as { Emoji?: unknown }).Emoji;
    return typeof emoji === "string" && emoji.trim() ? emoji : null;
  } catch {
    return null;
  }
}

/** The glyph for one of Apple's named list icons; the plain bulleted list for one not known. */
function emblemIcon(emblem: string | null | undefined): LucideIcon {
  const name = (emblem ?? "").trim().toLowerCase();
  const exact = EMBLEM_ICONS.get(name);
  if (exact) return exact;
  const match = /^([a-z]+)(\d*)$/.exec(name);
  const family = match ? EMBLEMS[match[1]] : undefined;
  if (!family) return List;
  const n = match?.[2] ? Number(match[2]) : 1;
  return family[(n - 1) % family.length] ?? family[0];
}

/**
 * A list's own icon, as the person chose it on their iPhone: its emoji, or the glyph for
 * Apple's named icon. Before, only five families were known and every emoji was dropped, so
 * most lists showed the same plain icon (#40).
 */
export function ListEmblem({ emblem }: { emblem: string | null | undefined }) {
  const emoji = emblemEmoji(emblem);
  if (emoji) {
    return (
      <span className="list-emoji" aria-hidden="true">
        {emoji}
      </span>
    );
  }
  const Icon = emblemIcon(emblem);
  return <Icon size={16} strokeWidth={2.1} fill="none" aria-hidden="true" focusable="false" />;
}

export function Glyph({ name, className }: { name: GlyphName; className?: string }) {
  const { icon: Icon, filled } = ICONS[name];
  return (
    <Icon
      className={className}
      size={16}
      strokeWidth={2.1}
      absoluteStrokeWidth={false}
      fill={filled ? "currentColor" : "none"}
      aria-hidden="true"
      focusable="false"
    />
  );
}
