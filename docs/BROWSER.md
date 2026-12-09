# Browser support

Grid targets current evergreen browsers. It has no transpiler, polyfill or
legacy build, and no external font/image dependency.

## Required platform features

- `fetch`, `AbortController`, `URLSearchParams`, `sessionStorage`;
- `EventSource` for live revisions;
- SVG DOM creation and Canvas 2D;
- CSS custom properties, grid layout and media queries;
- `prefers-reduced-motion`.

These are present in current Chrome/Edge, Firefox and Safari. The Playwright
acceptance runs Chromium. Headless HTTP tests do not require a browser.

## Rendering

- The page is authored for desktop operations; it reflows at 1080 px and 760 px.
- On narrow screens the asset list is hidden and the inspector moves below the
  workbench; the diagram remains.
- Fonts use the operating system UI stack and monospace stack. No webfont is
  downloaded.
- The SVG has a fixed 1000×560 viewBox and scales with its container.
- Charts redraw on tab activation and window resize; hidden tabs skip drawing.

## Live updates

An `EventSource` connects to `/events?token=…`. It receives revision-only
events, and the client fetches state when needed. If the connection drops, the
browser reconnects automatically; the badge shows reconnecting, and the client
refetches when live again. There is no polling loop in the normal path.

## Token handling

The browser reads the token from the launch query, stores it in
`sessionStorage`, and removes it with `history.replaceState`. If the token is
missing, the UI shows an unauthorized badge and requests do not proceed.

## Offline

After the initial local page load, everything is served by the Rust process on
loopback. There are no CDN, analytics, font or image requests. The machine can be
disconnected from the internet and the Studio still works.

## Not supported

- Text-mode or terminal browsers.
- JavaScript disabled.
- Browsers without `EventSource`; the status becomes `unsupported`, and the
  initial state still loads because `fetch` may be present. The UI is not
  designed for this mode.
- Internet Explorer and other legacy engines.
- Mobile touch gestures beyond normal click/tap and scrolling; there is no
  pinch-zoom-specific diagram gesture.
