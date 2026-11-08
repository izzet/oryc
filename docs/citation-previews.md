# Citation previews: design and implementation

Status: implemented for linked numeric citations. Implementation scope,
limitations, and verification are recorded below.

## Recommendation

Build a local preview for confidently identified, linked bibliography citations.
Use extracted reference text first; defer title/author parsing and unlinked
citation detection. Measure extraction on representative papers before wiring
the interaction into the reader.

The initial proposal is feasible, with three qualifications:

- An internal link is not necessarily a citation. Figures, sections, footnotes,
  and bibliography backlinks must retain their existing behavior.
- A destination is an anchor, not an entry boundary. A complete-reference
  fallback is possible only when both boundaries can be established. Otherwise
  show a labeled excerpt or leave ordinary navigation intact.
- Extracted text cannot promise the exact printed wording: PDF.js normalizes
  whitespace, and PDFs may have ligatures, missing glyph mappings, or reading
  order problems. Call it reference text extracted from the PDF.

## Current integration points

- `src/lib/pdf/reader.ts` owns PDF.js documents, link service, event bus, staged
  rendering, and teardown. Add the PDF-specific adapter and scene-owned cache
  here; keep PDF.js objects out of the Svelte component.
- `src/features/reader/Reader.svelte` owns presentation and reading controls.
  It should own the preview component and receive typed preview state from the
  engine through a separate callback. Preview changes must not invoke the existing
  `changed()` callback, which schedules reading-position persistence.
- `src/styles/app.css` applies inversion to `.inverted .page`. Mount the preview
  as a sibling of the PDF scroller inside `.pdf-host`, outside page elements.
- Successful loads replace `Scene` atomically. Failed replacements retain the
  old scene. Color changes currently reload the PDF too.

Paths above are relative to `typescript/sshpdf-desktop-ui/`.

## First-release contract

Support linked numeric bibliography citations with enough destination and
layout evidence to distinguish them from other internal links. Named
destinations such as `cite.*` are useful evidence, not a required convention or
proof on their own. Author-year links can be added after corpus validation;
do not infer author-year matching in the first release.

Show a citation label, extracted reference text, and destination page. Omit
separate author/title fields initially. Use three explicit extraction outcomes:

| Outcome                                      | Presentation                          | Copy action    |
| -------------------------------------------- | ------------------------------------- | -------------- |
| Entry boundaries established                 | Reference text                        | Copy reference |
| Citation established, boundaries incomplete  | Reference excerpt, labeled as partial | Copy excerpt   |
| Citation not established or text unavailable | Preserve normal link behavior         | None           |

Page-only destinations require an unambiguous label match within a recognized
bibliography region. Never pick the nearest arbitrary paragraph. Scanned PDFs
without usable text remain navigable; OCR is outside this scope.

Groups such as `[1–8]` and `[10, 44–46]` expand into one preview showing a single
reference at a time. A numbered selector highlights the active reference, with
a position counter and bounded previous/next buttons. Left/right keys on the
reference controls also browse the group. Switching entries clears copy status
and resets content scrolling; a new group starts at its first entry.
The pager stays at the same screen position when entry heights change; long
content scrolls within the remaining viewport space. At a boundary, focus moves
from an arrow that is about to become disabled to the selected reference number.
The header sits outside the scrolling reference body, keeping symmetric outer
padding without reserving an empty scrollbar gutter beside the header.
Single references share the same bracketed-number header, spacing, and divider;
the position counter and navigation arrows appear only for groups. Destination
page information appears beside the reference actions in both cases.
Associate their printed labels with the actual PDF links in visual order, then
look up unlinked middle members in the bibliography. Every entry gets its own
copy/navigation actions; unresolved entries remain explicitly labeled and have
no guessed actions. Source clicks retain the PDF's original destination.
Expansion is capped at 50 unique labels and eight candidate bibliography pages.
Ambiguous source groups retain individual previews rather than combining unrelated links.

## Ownership and data flow

```mermaid
flowchart LR
    A[Annotation interaction] --> B[PDF.js adapter]
    B --> C[Scene reference resolver]
    C --> D[Page text and layout cache]
    D --> E[Entry extraction and classification]
    E --> F[Typed preview state]
    F --> G[Svelte preview]
    G --> H[Copy extracted text]
    G --> I[Existing PDF link service]
```

Suggested responsibility split, introducing modules only as implementation needs
them:

- `lib/pdf/citations.ts`: destination resolution, annotation lookup, caching,
  request coordination, and PDF.js integration.
- `lib/pdf/reference-layout.ts`: pure geometry, line/column reconstruction,
  citation classification, and entry-boundary logic.
- `features/reader/CitationPreview.svelte`: rendering, placement, focus, and
  hover/focus interaction state.

The engine emits a source identity, source label, anchor rectangle, destination,
and extracted text. Grouped results carry ordered entries with their individual
destinations; an absent reference/destination represents an unresolved member.
An extracted reference includes text, page number, source rectangles, and an
explicit entry/excerpt outcome.
Use typed outcomes rather than a made-up numerical confidence score. DOM anchors
and PDF.js proxies stay in the adapter. Navigation actions must verify that the
source scene is still current.

## Finding and activating citations

Use delegated pointer/focus handlers on the committed scroller, not one handler
per rendered annotation. Pages may be rerendered or recycled.

Map the interacted annotation's DOM ID and page number back to
`getAnnotations({ intent: 'display' })`; use the annotation's original `dest`,
not a parsed link hash. Recover the source label from text geometry overlapping
the annotation rectangle: PDF annotation anchors need not contain citation text.
Keep DOM selectors and annotation event assumptions inside the adapter.

The implementation checks these assumptions against the project's pinned
`pdfjs-dist` 6.5.438, using generated linked PDFs and the actual WebView2 app.
This version exposes point conversion, so rectangle conversion explicitly
transforms both corners rather than assuming a rectangle-conversion method.

Do not override the link service globally or fork PDF.js. Once a rendered
annotation is positively classified, mark it as preview-capable. Clicks dismiss
the preview in the capture phase, then continue to PDF.js's native link handler.
Preserve ordinary navigation, modified clicks, and unavailable cases.

Classification can run lazily for visible annotation layers after rendering,
with pointer/focus requests taking priority. If classification is still pending
at click time, retain normal navigation for that click; do not delay arbitrary
internal navigation while parsing. Positive classifications enable hover/focus previews.

For a group, use a DOM Range over the rendered text layer to measure brackets,
dashes, and numbers across text nodes. Fall back to the linked endpoint bounds
when text-layer geometry is not available yet. Refresh ranges after text-layer
rendering and rerenders. Delegated pointer hit testing includes the unlinked dash
without placing an overlay over native PDF links or estimating glyph widths.

## Resolving a reference

1. Resolve named destinations individually through `getDestination()`. Resolve
   page references through `getPageIndex()`; distinguish zero-based page indexes
   from one-based viewer page numbers. Validate indexes and destination shape.
2. Interpret destination modes explicitly. `XYZ` and `FitH` may provide useful
   coordinates; `Fit`, null coordinates, and some other modes provide less
   information. Never interpret absent coordinates as an entry at the page top.
3. Extract the target page using `getTextContent()`. Transform destination,
   annotation, and text geometry into one canonical page coordinate system using
   PDF.js viewport transforms. Account for crop box offsets and intrinsic page
   rotation; display zoom and user rotation must not change entry identity.
4. Reconstruct fragments into lines using baseline and font-relative tolerances.
   Split columns before sorting lines into reading order. Do not merge text from
   opposite columns merely because it shares a baseline.
5. Identify entry starts using numeric markers, hanging indents, spacing, and
   bibliography context. Match the source label and target anchor to the same
   entry. A bibliography heading may be on an earlier page, so support strong
   repeated entry structure as evidence too. Anchor names alone are insufficient.
6. Walk through wrapped lines until the next established entry start. Reject
   headings, page furniture, and unrelated columns. Follow a column or page
   continuation only when supported by layout evidence, initially capped at one
   adjacent page; otherwise return a labeled partial excerpt.
7. Preserve extracted punctuation and conservative line breaks. Avoid speculative
   dehyphenation or author/title segmentation. Retain provenance rectangles to
   diagnose merges and compare extraction with the printed reference.

Do not scan every page or enumerate every destination at open. Cache annotation
maps, normalized page layouts, individual destination resolutions, and extraction
results, including in-flight promises and negative results. Bound the page-layout
cache and background concurrency; tune limits from corpus measurements. Avoid
calling page cleanup methods on PDF.js pages owned by the active viewer.

## Interaction and accessibility

- Hover or keyboard focus opens a transient preview after roughly 300 ms.
  A short close delay lets the pointer cross into the card. Entering the card
  cancels dismissal; moving between citations replaces pending requests.
- Clicking a citation or pressing Enter navigates directly to its reference.
  Provide an explicit close button for the hover preview. Tab can reach card
  actions. Do not steal focus for a hover preview or trap focus in this nonmodal UI.
- Escape closes the preview first, before the existing find-bar Escape handler.
  A keyboard dismissal returns focus to the source when it still exists.
  Outside clicks dismiss. Track pointer occupancy separately from keyboard
  focus, and keep the card open while either remains inside.
- The card offers Go to reference through the existing link service and Copy
  reference/excerpt. Copy plain extracted text using the WebView clipboard API,
  verify support in the built Tauri app, and show an inline failure if it fails.
  Do not add a Rust clipboard permission unless the platform actually needs it.
- Use a labeled nonmodal popover/dialog pattern with appropriate source
  relationships; an interactive card is not an ARIA tooltip. Provide an accessible
  source label when PDF.js has not supplied one. Keyboard opening should make
  loading/result changes perceivable without hover announcements stealing focus.
- Clamp placement to the reader host, flip above when needed, and allow internal
  scrolling for long entries. Reposition on host resize (including outline
  toggling). Close on PDF scroll, zoom, rotation, or source detachment to avoid
  stale anchors. Scrolling within the card must not close it.

Render PDF-derived strings as text, never HTML. Preserve the existing external-link
policy; DOI links and online metadata are outside the first release.

## Reload and cancellation

Create the resolver for each scene; activate its listeners only when that scene
commits. Tag every request with scene identity and a monotonically increasing
interaction ID. Check both after each asynchronous boundary before publishing.

Abort listeners, timers, and queued work and clear caches when the scene is
replaced or cleared. PDF.js calls may not support per-call cancellation: discard
late results rather than treating `AbortController` as cancellation of those calls.
Destroying the old loading task remains the reader's responsibility.

While a replacement is staging, the current scene remains usable. On successful
commit close its card and dispose its resolver. On failed replacement preserve
the current scene and resolver. A color reload gets a fresh cache initially;
sharing caches across equivalent snapshots is a later optimization.

## Validation and implementation order

1. **Extraction spike:** install the locked dependencies and validate the adapter
   against the pinned PDF.js version. Use a small, recorded corpus of real papers
   covering single/two columns, numeric styles, wrapped and split entries,
   author-year controls, page-only links, figure/section links, and no-text PDFs.
   Record expected citation targets, entry text/bounds, ambiguity, and exclusions.
2. **Pure resolver:** test destination modes and geometry, column boundaries,
   continuation, repeated citations, ambiguous matches, and deliberate abstention.
   Review every proposed full entry against the printed reference. Treat any
   wrong-entry match or neighboring-entry merge in the agreed corpus as a blocker;
   report correct-entry coverage, excerpt coverage, abstentions, and latency
   separately. This is a corpus gate, not a claim of universal correctness.
3. **Reader integration:** add scene ownership and delegated interactions, then
   the preview UI. Verify focus, copy, positioning, all appearance modes, and
   preservation of ordinary links in the actual WebView2 app.
4. **Lifecycle regression:** extend the existing built-app harness with generated
   citation fixtures and cases for hover A then B, reload during extraction,
   successful/failed replacement, close, rotation, and zoom. The current fixture
   has no bibliography citations, so existing reload checks alone cannot validate
   this feature. Run frontend check/lint/build and relevant application E2E.
5. **Expansion:** only after measured results, consider linked author-year styles,
   unlinked detection and separately formatted metadata.

## API references

- [PDF.js document/page API](https://mozilla.github.io/pdf.js/api/draft/api.js.html)
  describes destination lookup, page references, annotations, and text extraction.
- [Annotation-layer source](https://github.com/mozilla/pdf.js/blob/master/src/display/annotation_layer.js)
  shows annotation IDs and per-anchor click navigation.
- [Link-service source](https://github.com/mozilla/pdf.js/blob/master/web/pdf_link_service.js)
  shows internal destination navigation.

These upstream references explain the design; compatibility must be checked
against the locked package before implementation.

## Implemented scope

The first version supports linked numeric references, with transient hover/focus
previews, direct click/Enter navigation, selectable text, copy, Go to reference, Escape,
outside dismissal, and keyboard access to actions. Unclassified links retain
PDF.js navigation, including clicks while classification is still pending.
The card lives outside the filtered page elements.

The scene owns bounded page-layout, annotation, destination, and result caches.
Extraction runs lazily, with a two-operation concurrency limit for page text and
annotations. Pending interactions carry request identities; disposed scenes cannot
publish results. Successful reloads dispose the old preview and cache; failed
reloads preserve both. Appearance changes also rebuild the scene.

Numeric source labels may be part of a whole-line PDF.js text item. Matching
uses the destination anchor to disambiguate those labels; it does not interpolate
character indexes from proportional-font line widths. An anchor just below the
previous entry selects the following baseline rather than the nearest baseline.
Repeated numeric entry starts establish column boundaries before line assembly,
preserving widely spaced words within each column.

Limitations are deliberate: no title/author field parsing, online metadata,
unlinked citation detection, author-year matching, or OCR. Group members may be
resolved from numbered bibliography entries even without their own source links.
Cross-page/column continuations and uncertain final boundaries produce labeled excerpts. Unsupported
writing directions and coordinate destinations on intrinsically rotated pages
abstain. User rotation does not change canonical extraction geometry.

## Verification and isolation

`pnpm test:citations` runs eleven focused regression tests, including actual PDF.js
extraction from generated two-column references, ordinary-link exclusion, named
and explicit destinations, missing coordinates, viewport offsets, grouped-label
disambiguation, year-only continuation lines, and late completion after disposal.
Grouped fixtures cover eight entries across two bibliography pages and columns,
a short right-column bibliography beside body text, mixed lists, and unresolved
members. Malformed/reversed/oversized ranges decline expansion.
It is included in `pnpm validate` and the CI quality job.

For an optional corpus report, supply PDFs explicitly:

```powershell
pnpm test:citations .verification/citations/attention.pdf .verification/citations/rag.pdf .verification/citations/resnet.pdf
```

On 2026-11-07, reports for [Attention Is All You Need](https://arxiv.org/abs/1706.03762),
[Retrieval-Augmented Generation](https://arxiv.org/abs/2005.11401), and the
two-column [Deep Residual Learning](https://arxiv.org/abs/1512.03385) produced:

| Paper     | Internal link annotations | Full-entry previews | Excerpts |
| --------- | ------------------------- | ------------------- | -------- |
| Attention | 95                        | 72                  | 4        |
| RAG       | 153                       | 118                 | 12       |
| ResNet    | 283                       | 172                 | 2        |

These are annotation counts, including repeated citations. Internal links also
include figures/tables/sections; this table is not an accuracy percentage. The
corpus reports are exploratory and not a complete manually labeled benchmark.
Review of extracted entries found and drove regressions for a wrong adjacent
reference and omitted widely spaced text. No universal PDF-layout claim is made.

The built-app harness in `src/lib/verification.ts` exercises preview interaction,
focus, appearance modes, copy success/failure through a stubbed clipboard, and
successful/failed replacement. Group checks hover the actual unlinked dash,
select entries by number, arrows, and keyboard, verify the counter and boundary
button states, copy and navigate to an unlinked middle member, verify mixed
groups and missing-member messages, and preserve native endpoint clicks.
It uses `SSHPDF_TEST_DATA_DIR` under the current worktree. The user's clipboard
is not modified by this harness.

The combined harness retains the continuous-page layout tests and verifies dismissal
of old citation anchors on fit rescaling, followed by a preview constrained to
the resized reading area. Fit checks query the current scene after appearance
reloads rather than measuring detached page elements.

For this worktree's desktop validation, a local ignored Tauri override sets the
test window to `visible: false` and `focus: false`. Build without installing:

```powershell
pnpm build --features e2e --config C:/absolute/path/to/tauri-citations.json
node tools/e2e.mjs
```

Override contents:

```json
{
  "app": {
    "windows": [
      {
        "label": "main",
        "width": 1240,
        "height": 900,
        "visible": false,
        "focus": false
      }
    ]
  }
}
```

This compiles a hidden test executable; rebuilding without the override restores
normal visibility. Do not distribute that test executable. Use a separate checkout
or `CARGO_TARGET_DIR` to keep binaries and frontend output separate from a running
development instance. The test profile isolates settings and cache. No dev server,
remote test, installation, or restart of an existing desktop process is involved. Hidden tests verify
DOM geometry and behavior; they do not constitute manual visual QA.
