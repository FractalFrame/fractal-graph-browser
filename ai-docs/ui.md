# Browser interface

Owner: `graph-web/static/`. [Web API](web-api.md) owns transport,
[Result format](results-format.md) owns imports/exports, and
[Connections](connections.md) owns token replacement semantics.

`app.js` owns per-tab views, navigation and interactions. `api.js` owns the
local-session fetch wrapper and JSON saving. `results.js` owns presentation
helpers, pagination and import validation. `events-worker.js` shares an SSE
connection across same-origin tabs; three-second local snapshot polling also
provides recovery/fallback. The worker holds no Graph credentials.

`theme.js` initializes the theme before the stylesheet loads and owns the
header's Dark theme toggle. Dark is the default, with charcoal/deep-navy
surfaces and red accents inspired by [FractalFrame](https://fractalframe.eu/).
The toggle switches between dark and light and exposes its state through
`aria-pressed`. Only the theme preference (`light` or `dark`) is saved in
local storage under `fractal-graph-browser-theme`, and restored on subsequent
page loads on the same origin. Invalid or unavailable storage defaults to dark;
storage failures do not prevent switching themes within the current page.
Native controls follow the selected color scheme. Theme changes apply to all
panels, results, notices, menus and the Properties dialog.

Tabs have independent search input, scope, selected row, current collection,
sort/page and navigation history. Background activity is shared per selected
connection. Background activity and collection status precede the result table.
Synchronized pagination controls appear above and below the table. Results append
from local job ranges and render 50/100/200 rows per page; sorting, keyword
filtering and pagination cause no Graph requests. Late responses update
their original collection, not a newly opened location. History is bounded to
20 entries. A released current collection becomes a browser-local snapshot.

The collapsible Filter rules editor supports an ordered list of Include and
Exclude rules. Each nonblank rule matches one case-insensitive literal phrase
across names, URLs/paths, readable summaries, resource IDs and captured metadata
values. Property names themselves are not search text. Include keeps matching rows;
Exclude removes them. Each rule receives only the preceding rule's output;
later Include rules cannot restore removed rows. Per-rule counts show input
and output sizes. Rules can be added, edited, removed, moved up/down or cleared.
Blank rules have no effect.

The pipeline runs on all collected rows before sorting/pagination, including
new streamed rows and offline imports. Edits reset the page and react immediately
without rebuilding the focused editor input. Counts show matching and collected
totals. Rules are retained with their in-memory collection across navigation;
they do not change the Graph query, export payload or downloaded selection.

Each item's search summary appears beneath its name, clamped to two lines with
the full snippet available on hover and in captured Properties. Graph highlight
tags are removed, omission markers become ellipses, and entities are decoded.
Snippets are inserted as text nodes, never HTML. Keyword filtering uses the same
readable summary text. Rows without a summary retain the compact name layout.

Click site/library/folder to navigate. A file click or right-click opens the
Open directory/Download/Properties menu. Folder right-click opens the same menu.
Open directory is a context menu action. Containers open directly in Browse;
files open their parent folder and are selected when
present in the listing. Known parent IDs or captured root-relative paths avoid
an unnecessary file metadata lookup. Missing parents/unclassified items are
resolved through live Properties first. Remote aliases do not use the alias's
captured parent as the target parent. The selected connection authorizes the
operation; the original search collection and its rules remain available.
Download is disabled for site rows. Unclassified items can resolve metadata to
decide navigation. The Parent directory row uses resource parent identity;
breadcrumbs and Back are separate navigation controls. Keyboard Enter, arrows,
Shift+F10 and Escape cover row/menu actions; slash focuses search.

Properties initially displays captured metadata. Its explicit refresh action
fetches metadata only. No previews, thumbnails or content fetches occur while
searching, importing or inspecting captured properties. Download queues only
the explicitly selected resource; job controls cancel or resume paused work.

Keep user-visible text to labels, concise operation feedback and actionable
errors. Authentication explanations and implementation details belong in the
engineering docs, not panel prose. The interface uses system fonts and static
SVG/CSS, without external dependencies, browser databases or saved credentials.
