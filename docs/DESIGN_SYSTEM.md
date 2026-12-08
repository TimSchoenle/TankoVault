# Design system

The design system the SPA is built to: tokens, component inventory, per-screen breakdowns and
interaction rules.

`web/frontend/input.css` and `web/frontend/crates/inkstone-ui` are the implementation. Source
files cite this document by section (`docs/DESIGN_SYSTEM.md` §7.1), so section numbers do not change. Where
the shipped UI and this document disagree, the code is right and this document is the bug.

---

## 1. Design language

A calm, high-contrast, **dark-first** reading environment: closer to print manga and sumi-e
ink than the usual neon-on-black tracker. Contrast comes from tonal ramps, not saturation.
Vermilion is the single bold accent (a hanko-seal red), used as a **line and a glow**
(active-nav stroke, unread badges, primary CTAs, progress fills) never as a flood. A second
jade/teal role carries "healthy / synced / up-to-date". This is a direct evolution of the
project's existing **"Inkstone"** direction (`docs/ARCHITECTURE.md` §17.1): same palette, same
philosophy, richer surface.

**Signature devices** (use sparingly, keep everything else quiet):
- Active-nav **3px vermilion bar** on the left edge, animated `scaleX` from the left.
- Cover cards with a **hue-derived gradient** placeholder and a bottom scrim carrying
  source-count and rating.
- **Mono numerics** everywhere counts/dates/IDs appear (fast numeric scanning).
- A pulsing **live dot** for real-time surfaces (console, SSE).

---

## 2. Color tokens

The palette, all three themes and all five accents are generated: the source is
`web/frontend/crates/inkstone-ui/styles/tokens.json`, rendered into `inkstone-tokens.css` beside
it by `cargo run -p xtask -- design-tokens`. `xtask repo-lint` checks that the CSS is current and
that every declared contrast pair clears its floor in every theme and accent. The tables below
describe the dark theme; the JSON is the authority.

Themes: Inkstone Dark (default), Warm Paper (`data-theme="light"`), and Ink Contrast
(`data-theme="contrast"`): a black ground with text at 7:1 or better and control edges at 3:1.

### 2.1 Ground & surface (dark, default)

| Token | Hex | Role |
| --- | --- | --- |
| `--bg` | `#0B0E13` | App background (near-black, faintly blue) |
| `--rail` | `#0C1016` | Sidebar / filter panel / table header ground |
| `--surface` | `#12171E` | Raised cards, inputs, buttons (secondary) |
| `--surface-2` | `#0E131A` | Deeper cards (console tiles, chapter list, settings) |
| `--surface-feed` | `#0F141A` | Feed day-header ground |
| `--surface-unread` | `#101720` | Unread notification row |

### 2.2 Borders & hairlines

| Token | Hex | Role |
| --- | --- | --- |
| `--border` | `#1A212A` | Structural dividers (rail, header, panel edges) |
| `--border-ctl` | `#232A33` | Control borders (inputs, buttons, chips) |
| `--border-row` | `#161C24` | Row dividers inside lists/tables |
| `--border-soft` | `#1E262F` | Progress-bar track, subtle card borders |
| `--danger-edge-floor` | `0%` / Ink Contrast `100%` | Least `--danger` in a danger button border; the edge mixes `max(--ik-edge-strong, floor)`, so Ink Contrast draws it opaque (5.4:1) |

### 2.3 Text ramp

| Token | Hex | Role |
| --- | --- | --- |
| `--text` | `#F2EFE9` | Primary text (warm off-white) |
| `--text-2` | `#c9cfd6` | Secondary body (synopsis) |
| `--text-3` | `#B8C0CA` | Control labels, secondary buttons |
| `--muted` | `#8A94A0` | Secondary / meta text |
| `--faint` | `#5c6672` | Timestamps, placeholders, kbd hint |
| `--faint-2` | `#4d5763` | Nav group headers |
| `--icon-off` | `#7c8794` | Inactive nav icon |

### 2.4 Accent (vermilion: default)

| Token | Hex | Role |
| --- | --- | --- |
| `--acc` | `#E4572E` | The accent: active nav, CTAs, unread, progress start |
| `--acc2` | `#f07a56` | Lighter accent: progress end, "manhwa" type |
| `--acc3` | `#f2a993` | Accent text on tinted surfaces (chips, pills) |
| `--acc-dk` | `#b83a17` | Gradient dark stop (logo, brand tile) |
| `--acc-fill` | `#cf4923` | Solid accent fill under a label (primary button, badges) |
| `--on-acc` | `#fff` | The label on `--acc-fill` (4.5:1 for every accent) |
| `--acc-ink` | `--acc3` / Warm Paper `--acc-dk` 84% toward black | Accent **text**, on the ground or on a tint |
| `--ring` | `--acc` / Warm Paper `--acc-ink` | Focus ring and focused control edge (3:1 on every surface) |

Tinting convention: fill = `color-mix(in srgb, var(--acc) var(--ik-tint-*), transparent)`, edge
= `color-mix(… var(--ik-edge*), transparent)`, text = `var(--acc-ink)`. Text never sits in `--acc`,
`--acc3`, `--jade`, `--jade-bright` or `--star`: each fails AA as text in at least one theme. The
`*-ink` tokens (`--acc-ink`, `--jade-ink`, `--star-ink`) alias the bright stop in the dark theme and
a dark one in Warm Paper. White text never sits on `--acc` (3.7:1); a filled control uses
`--acc-fill`.

### 2.5 Semantic role colors

Colour encodes **health** and nothing else. Four stops signal, and they do not change with the
theme because they encode data, not chrome:

| Token | Value | Meaning |
| --- | --- | --- |
| `--color-health-ok` | `#3da88f` | active, running, completed |
| `--color-health-warn` | `#cba43c` | degraded, challenged, solving |
| `--color-health-bad` | `#db4a2b` | blocked, failed |
| `--color-health-inert` | `#8a94a0` | disabled, queued |

Every role token points at one of them (`--color-state-*`, `--color-run-*`) or at `--muted`.
Content type and series status do not signal: they are `--muted`, and a mono `.ik-typemark`
initial says the type. Running and completed share the ok stop; the hollow or filled `.ik-ring`
says which. Do not give a role token a hue of its own to tell rows apart.

| Purpose | Value(s) |
| --- | --- |
| Jade base / bright / ink | `#2E8B78` / `#3DA88F` / `--jade-ink` (success, synced) |
| Rating star / caution ink | `#CBA43C` / `--star-ink` |
| Exclude-tag | border/text `#a94436` |

**Danger** is its own role: `--danger` `#E4572E` (tint and edge), `--danger-ink` (text),
`--danger-fill` `#CF4923` with `--on-danger` (a solid destructive control). It is fixed, not an
alias of the accent, so destructive and failed states stay red whichever accent is chosen.
`Tone::Danger` draws from it on buttons, pills, dots and callouts.

Pill recipe (state chips): tint `--ik-tint-pill` (13%), edge `--ik-edge-strong` (55%), text the
tone's `*-ink`; mono, uppercase, `letter-spacing:.05em`, `--ik-radius-pill` (20px), `--ik-pad-pill`
(4px 10px). The tones are `acc`, `danger`, `jade`, `amber`, `ghost` and `run`.

### 2.6 Cover gradient recipe (placeholder art)

Each series derives two hues (`H`, `H2 = (H+40+rand·60) mod 360`). The **cover style** knob
picks the recipe:

- **ink** (default): `linear-gradient(155deg, hsl(H 44% 27%) 0%, hsl(H2 40% 13%) 60%, hsl(H2 34% 8%) 100%)`
- **duotone**: `linear-gradient(155deg, hsl(H 20% 27%) 0%, hsl(H 26% 15%) 45%, hsl(H 34% 8%) 100%)`
- **vivid**: `radial-gradient(120% 120% at 20% 0%, hsl(H 74% 46%) 0%, hsl(H2 80% 26%) 55%, hsl(H2 72% 12%) 100%)`

A large `Bricolage Grotesque` initial at `rgba(255,255,255,.09–.13)` sits centered as the
fallback glyph. In production this is the placeholder behind a lazy-loaded `cover_url`.

---

## 3. Typography

| Role | Family | Weights | Used for |
| --- | --- | --- | --- |
| Display | **Bricolage Grotesque** | 400–800 | Wordmark, page/hero titles, section headers, KPI values, cover initials |
| Body / UI | **IBM Plex Sans** | 400/500/600/700 | All UI text |
| Data / labels | **IBM Plex Mono** | 400/500/600 | Chapter numbers, counts, timestamps, IDs, uppercase kicker labels, `⌘K` hint |

**Component type scale.** `inkstone.css` names every size its rules use, and no rule writes a
literal: `--ik-size-micro` 11 · `-caption` 11.5 · `-small` 12 · `-meta` 12.5 · `-ui` 13 ·
`-label` 13.5 · `-body` 14 · `-title` 15 · `-heading` 17. The per-control tokens (`--ik-font-btn`
and so on) are undeclared by default and read with their step as the fallback, so overriding
either one on any element reaches the controls inside it.

**App type scale (px):**

| px | Usage |
| --- | --- |
| 9–11 | Mono pill/kicker labels, badges |
| 12–13 | Secondary/meta text, chip labels |
| 14–15 | Body, buttons, card titles |
| 16–20 | Section subheads, sidebar headings |
| 22–28 | Page titles, stat numbers |
| 26–30 | KPI values |
| 34–38 | Hero titles (`-0.02em` tracking) |
| 56–96 | Cover fallback initials |

Line-height: `1.05` on hero titles, `1.3` on card titles, `1.55–1.7` on body/synopsis.

---

## 4. Spacing, radius, elevation

- **Space scale:** `--ik-space-1` 2 · `-2` 4 · `-3` 6 · `-4` 8 · `-5` 10 · `-6` 12 · `-7` 14 ·
  `-8` 16 · `-10` 20 · `-12` 24 · `-20` 40 (px; the step is the value divided by two). Kit rules read
  a per-control padding or gap with its steps as the fallback
  (`var(--ik-pad-btn, var(--ik-space-5) var(--ik-space-8))`), so overriding the control token or
  a step on any element reaches the controls inside it. Odd paddings were rounded up onto the scale, so buttons,
  pills and chips are 2px taller than before it.
- **Utilities, not inline styles:** a one-off adjustment on a screen is a class from the
  "Utilities" block at the foot of `input.css`'s app rules: `ik-{m,mt,mb,ml,mr,mx,p,pt,pb,px,py,gap}-{step}`
  on the space scale, `ik-fs-{micro…lead}` on the type scale, `ik-c-{muted,faint,text-2,acc-ink,…}`
  on the text inks, and a few layout ones (`ik-min-w-0`, `ik-w-full`, `ik-ta-right`, …). They are
  `!important` because they replace inline styles and must keep their precedence. A `style:`
  stays only for a computed value or a length on no scale, and `xtask repo-lint`'s
  `inline-style-ceiling` fails when the count grows.
- **Radius:** one scale, the kit's: regions `--radius` 14px · list box 11 · controls
  `--ik-radius-btn` 10 · small controls 9 · xs controls and skeletons 8 · segments 7 · pills
  `--ik-radius-pill` 20 · chips and dots `--ik-radius-chip` 999px. There is no Tailwind radius
  scale beside it.
- **Grid density knob** drives the cover grid: cozy `card:232px / gap:22px` · standard
  `190/18` · compact `150/12`. Grid = `repeat(auto-fill, minmax(var(--card), 1fr))` (`.ik-grid`,
  owned by the kit).
- **Elevation:** covers `box-shadow: 0 8px 22px rgba(0,0,0,.35)`; hero cover
  `0 20px 50px rgba(0,0,0,.55)`. On this dark ground, elevation = edge and ambient shadow.
- **Sidebar** `--rail-w` 280px · **filter panel** 298px · **header** 64px sticky with
  `backdrop-filter: blur(14px)` · **measured column** `--measure` 1600px with `--gutter` 40px.
- **Scrims:** `--scrim` (55% black) behind a modal or sheet, `--scrim-strong` (62%) behind the
  step-up prompt.

---

## 5. Motion

Transitions name their timing: `--ik-dur-fast` 120ms (hovers, colour and border changes; the
140ms and 150ms ones folded into it), `--ik-dur-base` 160ms, `--ik-dur-slow` 250ms (the active
bar), `--ik-dur-enter` 350ms (view mount), with `--ik-ease` and `--ik-ease-out`. Loops keep their
own periods.

| Keyframe | Effect | Applied to |
| --- | --- | --- |
| `ikfade` | opacity 0→1, translateY 8px→0, `.3–.4s` | View mount (each screen root) |
| `ikbar` | `scaleX(0)→(1)` from left, `.25s` | Active-nav bar |
| `ikpulse` | opacity `.3↔1`, `1.6s` loop | Live dots (console, active run) |
| `ikflow` | background-position shift, `2s` linear loop | Active scan progress bar (barber-pole) |
| `ik-shimmer` | background-position sweep, `1.3s` loop | Skeleton placeholders |

All decorative motion must degrade under `prefers-reduced-motion: reduce` (quality floor §7).

---

## 6. Component inventory

Grouped by where they appear. Each maps to a Dioxus component in the plan.

### 6.1 App shell
- **Sidebar** (`250px`): brand lockup (gradient tile, `menu_book` glyph and `Tankō`**`Vault`**,
  mono tagline `SOURCE · TRACK · SYNC`); grouped **nav** (`MAIN` / `LIBRARY` / `OPERATOR`
  kicker headers, items with icon, label, optional count badge and active bar); **user footer**
  (circular avatar initial, username, status dot and `admin · synced`, settings gear → Account).
- **Header** (`64px`, sticky, blurred): search input (`max 520px`, leading `search` icon,
  trailing `⌘K` kbd chip, placeholder `Search 8,420 series, tags, authors…`); flex spacer;
  **notifications bell** with count badge. (The header's "AniList synced" pill was removed:
  link status belongs to Account → Sync, which is the surface that can act on it.)

### 6.2 Cards & rows
- **Cover card** (discover/search): 2:3, type pill (TL), unread badge (TR), bottom scrim with
  `layers` source-count, `star` rating; title (2-line clamp), status dot and chapter count.
- **Continue-reading card**: 64×90 cover, title, `ch N · via Provider`, progress bar, `% read`,
  `Next: N →`.
- **Feed row**: 38×52 cover, title, detail line, `+N ch` accent tag, relative time.
- **Rec cover card** (horizontal rail): 148×210, type pill, source-count, title, match line.
- **Watchlist card**: 40×56 cover, 2-line title, `ch N`, notify bell and unread count.
- **Notification row**: kind icon tile, cover thumb, `Title: text`, sub, relative time, unread
  left-bar and darker ground.
- **Source card** ("Read on"): 36×36 provider tile, name and `PRIMARY` badge, chapter count,
  `open_in_new`.
- **Related card** ("Readers also follow"): 2:3 cover and title, 2-up grid.
- **KPI tile**: label and icon, big mono value (role-colored), sub-line.
- **Provider health tile**: name and state pill, `series / solve%`, solve bar, last-scan age,
  left accent border in state color.
- **Run row**: state pill, provider, mode, run id, started, mini progress and `done/total`.
- **Failed-task card**: `provider · kind`, target path, red error line, left accent border.
- **Merge card**: `match %`, reason, A vs B compare (cover, meta and "Keep this"), `sync_alt`
  divider, "Not a duplicate".
- **User row / audit row / session row / pref row**: table/list rows (see screens §7.7–7.9).

### 6.3 Controls
- **Filter chip** (type/status): tinted when active (`acc 16%` fill, `--acc3` text).
- **Tag chip (3-state cycle)**: neutral → include (`+`, acc) → exclude (`−`, `#a94436`,
  line-through) → neutral. Click cycles.
- **Provider checkbox**: 16px box (checked = acc fill and white `check`), label, count.
- **Range slider** (year min/max, min-chapters): native `input[type=range]`, `accent-color:
  var(--acc)`.
- **Sort select**: native `<select>`, 6 options (updated / title / chapters / sources / rating /
  year).
- **Tab strips**: notifications (all/unread/chapters/sync), console (8 tabs), settings sub-nav
  (5). Active = tinted bg, acc border and acc text.
- **Toggle switch**: `40×22` track (acc when on), sliding knob.
- **Buttons**: primary (acc fill, white), secondary (surface and ctl border), icon (square 32–44),
  block. Chips/pills as above.
- **Text input / textarea**: surface bg, ctl border, `10px` radius; adapter config is a mono
  `340px` textarea.
- **Active-filter chip**: removable (`× close`), acc-tinted rounded.
- **Pagination**: Prev/Next, numeric page dots (active tinted) and mono `cursor:` hint.

### 6.4 States
- **Empty**: centered `search_off` glyph, headline, hint, "Reset filters" CTA.
- **Skeleton**: shimmer placeholders (never spinners on content).
- **Live pill**: dot (pulse when on) and `Live · 4s` / `Paused`.

---

## 7. Screen specs

The mockup exposes **9 screens** via a single `view` state. Nav order:
`MAIN → Home · Discover · Search` / `LIBRARY → Watchlist · Notifications` /
`OPERATOR → Console · Account`.

### 7.1 Home (dashboard): *new screen*
Landing for signed-in readers.
1. **Header block**: mono greeting (time-of-day) and `Welcome back, {name}`; right-aligned **3
   stat tiles**: new chapters (acc), reading (count), chapters read (jade).
2. **Continue reading**: `play_circle` heading and grid of continue-reading cards
   (`auto-fill minmax(300px,1fr)`).
3. **New in your watchlist**: `bolt` heading and "See all" → Notifications; card containing
   **day-grouped feed rows** (`TODAY` / `YESTERDAY` headers).
4. **"Because you read X" rows**: one or more horizontal scroll rails of rec cover cards, each
   with an `auto_awesome` jade heading and "recommended for you".

### 7.2 Discover
Two-pane: collapsible **filter panel** (`298px`) and **results**.
- **Filter panel**: `tune` "Filters" and "Reset"; active-filter count line; **CONTENT TYPE**
  chips; **STATUS** chips; **GENRES / TAGS** with `match: any/all` toggle + 3-state tag chips
  (include/exclude legend); **PROVIDER** checkboxes with counts; **RELEASE YEAR** dual range
  (`min–max`); **MIN. CHAPTERS** range; **SAVED PRESETS** list.
- **Results**: panel-toggle icon button, "Discover" title, **Sort** select; active-filter
  removable chips; `{N} series · page {p} of {n}` count; cover-card grid; **pagination** (Prev
  / page dots / Next and `cursor:` hint). **No-results** empty state with reset.
- Filtering logic in the mock is client-side over generated data; **production requires
  server-side filter/sort/pagination** (see plan §7.2 + §9).

### 7.3 Series detail
- **Hero**: blurred cover backdrop (`opacity .20; blur 30px`) and bottom fade; Back button;
  `186×270` cover; type pill, status dot and year; `38px` title; `by {author} · {alt}`; tag
  chips; **stat row** (rating★ / chapters / sources-layers); **actions**: `Continue ch N`
  (primary), `In watchlist` (bookmark), notify bell icon.
- **Body grid** (`1fr 340px`):
  - Left: **Synopsis**; **Chapters** header with read-progress bar and `%`; chapter list rows
    (`Ch N` mono, optional title, provider, date, unread dot / read check).
  - Right sidebar: **Read on** source cards (PRIMARY badge, chapter count, `open_in_new`);
    **Tracking** card (Status, Notify toggle, AniList synced); **Readers also follow** 2-up
    grid.
- **Data gaps vs. current API**: rating, author, alt-titles, tags, per-source `is_primary`,
  per-chapter read-state, and read-% are **not** in `SeriesDetail`/`ChapterDto` today
  (plan §9).

### 7.4 Watchlist
- Header: title, subtitle ("Drag a title between columns…"), `Sync AniList` and `New collection`
  buttons.
- **Kanban**: horizontally-scrolling columns: Reading (acc / `local_fire_department`), Planned
  (`#6FA8DC` / `schedule`), Completed (jade / `task_alt`), Paused (`#CBA43C` / `pause_circle`),
  Dropped (`#8A94A0` / `cancel`). Each: icon, label and count; draggable cards; column
  highlights on drag-over; drop moves status.
- **HTML5 drag/drop** (`draggable`, `onDragStart/Over/Leave/Drop`). Keep the `<select>` mover as
  the accessible fallback.

### 7.5 Notifications
- Header: title and `{N} unread · live push via SSE`; "Mark all read".
- **Filter tabs**: All / Unread / Chapters / Sync.
- **Rows**: kind icon tile (new_chapter `auto_stories` acc, source_added `add_link` `#6FA8DC`,
  completed `task_alt` jade, sync `sync` jade), cover thumb, `Title: text` and sub, relative
  time, unread left-bar.

### 7.6 Search
Big `56px` search field, `{N} results · trigram fuzzy match`, cover-card grid (reuses discover
card at a smaller size). Instant, keyboard-navigable.

### 7.7 Account & settings: *new screen*
Sub-nav (`236px`) and panel:
- **Profile**: avatar and identity, editable fields (display name, username, email, default
  language), 3 lifetime stat tiles.
- **Security & sessions**: password/2FA card; **active sessions** list (device, location, age,
  "this device" badge, Revoke / Revoke all).
- **Sync & integrations**: AniList connection card (pull/push, conflict policy segmented:
  Local / Remote / **Newest** wins); cross-device sync status.
- **Notification prefs**: toggle rows (new chapter, new source, sync events, email digest,
  Discord webhook).
- **Appearance**: theme picker (Inkstone Dark / Warm Paper): maps to the real light/dark
  toggle; optionally accent/density/cover-style knobs (§8).
- **Backend gaps**: profile update, sessions, AniList, 2FA, prefs have **no endpoints today**:
  build the shell, stub actions with clear TODO markers (plan §9).

### 7.8 Operator Console
`space_dashboard` header (role: admin), **live** pill and pause/refresh, **Trigger scan**. Design
uses a **tab bar** (the current code stacks all panels: plan §7.8 introduces tabs):
1. **Overview**: 9 KPI tiles and provider-health tiles.
2. **Live scans**: active-run banner (barber-pole progress, done/total/failed/ETA), recent runs
   list, failed-task triage.
3. **Providers**: table with inline-editable `base_url` (domain migration), adapter kind, state
   pill, scan/edit/disable actions, "Add provider".
4. **Challenge & solver**: active back-end card (TRAWL), 7d solve-success, per-provider
   solve bars and "Re-solve".
5. **Adapter test**: `providers.config` JSON textarea and "Test adapter (dry-run)" → parsed-sample
   panel side-by-side.
6. **Merge queue**: side-by-side A/B compare, Keep / Not-a-duplicate.
7. **Users**: table (user, email, role, tracked, state): **no list endpoint today**, stub.
8. **Audit**: action / object / who · role / age list.

### 7.9 Auth
Centered `400px` card: wordmark, "Sign in to sync your library", email/username and password,
"Sign in", "Create an account" link.

---

## 8. Theme knobs (optional, from the mockup's `data-props`)

| Knob | Options (default **bold**) | Effect |
| --- | --- | --- |
| `accent` | **vermilion** / amber / jade / azure / amethyst | Swaps `--acc*` set |
| `theme` | **dark** / light / contrast | Swaps the palette (§2) |
| `density` | cozy / **standard** / compact | Swaps `--card` / `--gap` |
| `coverStyle` | **ink** / duotone / vivid | Swaps cover gradient recipe |

Accent palettes: vermilion `#E4572E`, amber `#D98A2B`, jade `#2E9B7F`, azure `#3E86C9`,
amethyst `#8B5CF6`. Each `[data-accent]` block carries `--acc`, `--acc2`, `--acc3`, `--acc-dk` and
`--acc-fill` (vermilion `#cf4923`, amber `#a7671b`, jade `#28856c`, azure `#377ab9`, amethyst
`#8657f1`: each the accent stepped toward its dark stop until white clears 4.5:1).

---

## 9. Accessibility & quality floor (must hold)

Carried from `docs/ARCHITECTURE.md` §17.3: the redesign must not regress:
- Responsive to mobile; cover grid reflows to 2-up; sidebar collapses.
- Visible **keyboard focus rings** (`:focus-visible` 2px accent, offset 2px); full keyboard nav
  of lists, chips, and the command bar.
- `prefers-reduced-motion` respected (brush/live/flow animations degrade to static).
- Loading = **skeletons**, never spinners on content; errors **name what failed and how to
  retry**; empty states are invitations.
- **Optimistic** watchlist/progress/notify toggles with rollback on failure.
- **WCAG AA** contrast for all text/bg pairs **in both themes**: text takes an `*-ink` token,
  never a raw tone colour; a label on a solid accent sits on `--acc-fill`; focus uses `--ring`.
  `xtask repo-lint` measures every token pair in every theme and accent; the `inkstone-ui` tests
  and `models::tests::app_text_takes_an_ink_token` hold both stylesheets to the first rule.
- Copy is plain and action-named ("Add to watchlist" → toast "Added to watchlist").

---

## 10. Source-of-truth notes for implementers

- Every hex/px above was read from the original mockup, not guessed, and the shipped
  values live in `tokens.json` (palette and kit tokens) and `web/frontend/input.css` (app
  chrome): check there before trusting a number here.
- The mockup's data (series, providers, runs, users, sessions) was generated client-side for
  preview only: it defines *shape and states to support*, not real content.

---

## 11. Component roadmap

The kit (`crates/inkstone-ui`) should own every control two screens draw the same way. What is
still hand-built in the app, or was missing when another Dioxus app was mocked up on the kit
(the mp-stats legacy viewer: leaderboards, timelines, player profiles), is planned here in the
order it pays off. Each entry is a `Part` with tests against `inkstone.css`, its CSS moved out of
`input.css`, and every call site migrated in the same change.

**Tier 1: shipped with the gallery**

| Part | Replaces | Shape |
| --- | --- | --- |
| `Switch` | `.ik-switch` in `input.css`, two hand-built buttons in `series/tracking.rs` | `role="switch"`, `aria-checked`, `Size::Sm` |
| `Badge` | `.ik-nav-badge`, `.ik-tab-badge`, `.ik-wl-tile-badge` (three copies of one look) | count on `--acc-fill`, placement stays the host's |
| `Avatar` | `.ik-avatar` in the rail, profile and console users | initial or image, `Size::Sm`/`Md`/`Lg`, muted flag |
| `Pager` | the app's `Pagination` chrome and its `page_window` | prev/next, collapsed window, jump box; labels as props |
| Gallery | nothing; new | `/kit`, debug builds only: every part × tone × size in each theme |

**Tier 2a: shipped**

| Part | Replaced | Shape |
| --- | --- | --- |
| `Meter` | `.ik-progress` (plain, thin, split, indeterminate) | `percent` or `segments`, tone, `Size::Sm`; none of either is indeterminate |
| `StatTile`, `StatGrid` | the app's `Kpi` and `.ik-kpis` | label, value, sub, tone, `Size::Sm` |
| `PageHead`, `PageTitle` | `.ik-page-head`, `.ik-page-title`, `.ik-kicker` | kicker, title, supporting line, actions slot |
| `Live`, `LiveDot` | `.ik-live`, the console's inline live dot | a polite live region |
| `RunRing` | `.ik-ring` and `run_state_ring`'s class strings | health tone, `settled`; the host maps tones onto its health scale with `--ik-health-*` |
| `CodeBlock`, `CodeEditor` | `.ik-jsonblock` as a `<pre>` and a `<textarea>` | `wrap`, an action slot; `invalid` on the editor |

**Tier 2b: shipped**

| Part | Replaced | Shape |
| --- | --- | --- |
| `Breadcrumbs`, `Crumb` | nothing; new (mp-stats crumbs, console paths) | `nav` + `ol`, `aria-current="page"`; links are the host's, so the kit stays router-free |
| `Menu`, `MenuCatch` | `.ik-wl-menu*`, `.ik-langmenu`'s look, `.ik-menu-backdrop` | anchored list, roving focus, danger and separated entries, `menuitemradio` when `checked` |
| `Sheet` | `SettingsSheet`'s chrome (`.ik-prefs-scrim`, `-head`, `-close`), `.ik-sheet-backdrop`, `.ik-sheet`, `.ik-sheet-grip` | bottom or centred; focus on mount, kept inside by `Tab` sentinels, `Escape` and scrim close; the host restores focus to its opener in `on_close` |
| `DangerZone`, `DangerRow`, `InlineConfirm`, `TypeToConfirm` | `.ik-danger` and its `.grave`/`.ttl`/`.why`, `.ik-confirm`, `.ik-inline-confirm` | wording as props; the app's wrappers in `components/confirm.rs` supply it from the catalogue |
| `Timeline`, `TimelineEntry`, `PointStrip` | `.ik-timeline` and its `.val` | vertical log; a horizontal strip of pressed-state points with end labels |

**Tier 3: shipped**

| Part | Replaced | Shape |
| --- | --- | --- |
| `AppShell` | `.ik-app`, `.ik-main`, `.ik-content`, `.ik-skip` and the frame markup in `Shell` | rail, top, footer and bottom slots around the content landmark; geometry from `--ik-rail-w`, `--ik-gutter`, `--ik-chrome-h`. The rail, top bar and tab bar stay the app's own components |
| `CoverArt`, `CoverCardContent`, `cover_card_class` | the app's `Cover` internals, `.ik-cover*`, `.ik-card-title` | the image source is a prop and a failed load swaps in the fallback; the outer element is the host's (a router link) |
| `Tooltip`, `Toast`, `ToastDismiss`, `ToastRegion` | nothing; new | no portal: the tooltip is positioned against its trigger, shown on hover and focus, hoverable, and hidden by `Escape` while focus is in the trigger; the toast region is fixed and a polite live region, and keeps no timer |
| `AlphaIndex`, `AlphaDivider` | nothing; new (the mp-stats game index) | fragment links to the dividers, absent letters shown but inert |

- A document-level `Escape` for `Tooltip`, so a bubble shown by hover alone can be dismissed
  while focus is elsewhere. It needs a primitive that works on the desktop build, which has no
  `web-sys`; so does the next item.
- Wrap-around for `Sheet` and `Modal`: their `Tab` sentinels return focus to the panel, not to
  the first or last control, so Shift+Tab from the top does not reach the last control.
- Charts stay out of the kit: a sparkline or bar chart takes its colours from the tokens but its
  drawing belongs to a charting crate.
