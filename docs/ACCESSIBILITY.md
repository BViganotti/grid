# Accessibility

The Studio is a dense engineering console, but it aims to be usable without
relying solely on colour or pointer precision.

## Structure

- The document has a skip link to the diagram.
- Header, navigation tabs, main diagram, workbench and inspector use semantic
  `header`, `main`, `aside`, `section`, headings and lists.
- Tabs are native buttons with `role="tab"`, `aria-selected`, and associated
  panels. Panels are hidden with the `hidden` attribute.
- Icon-like actions always have text labels (“Trip breaker”, “Run N-1”), not
  glyph-only controls.
- Form controls have visible `<label>` text wrapping the input.
- Dynamic tables use header cells; event severity is text as well as colour.

## Keyboard

- Every control is a native button, input, select or textarea and is reachable
  with Tab.
- Escape clears the current selection and closes the inspector detail view.
- The diagram is not the only way to select equipment: the Assets lists provide
  native buttons for every bus, branch, generator and load.
- Charts are supplementary; the same results are stated in summary lines and
  tables. Canvas elements have `aria-label`s and nearby textual summaries.
- The skip link is visible on focus.

## Visual

- Colour is paired with text and position. Voltage classes are green/amber/red
  in the diagram, but the inspector shows numeric voltage and limit text, and
  the diagnostics tab lists violations explicitly.
- Contrast targets the dark console style; body text and labels use light
  colors on dark surfaces.
- `prefers-reduced-motion` disables transitions.
- Layout reflows at 1080 px and 760 px; the asset panel is hidden on narrow
  screens while the inspector and diagram remain.

## Known gaps

- The SVG diagram does not expose every individual element as a focusable
  control; the adjacent asset lists are the accessible equivalent.
- Tabs use native Tab navigation rather than arrow-key roving focus.
- Canvas charts have textual summaries but no full data-table alternative for
  every frequency sample; the underlying JSON state is available through the
  API.
- There is no dedicated screen-reader live region for every SSE update; the
  connection badge, event log and summaries update visually. A production tool
  would add throttled announcements.
- No formal WCAG audit has been performed; this document records design intent
  and gaps, not certification.
