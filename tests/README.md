Run from the repository root with Node 22 or later after npm ci.

- npm run test:admin checks event handling, audience attribution, proxy settings, location and retention.
- npm run test:dashboard runs a disposable SQLite instance on free loopback ports 5443 and 50002. Requires curl, nc, python3, sqlite3 and Brave on macOS or CHROMIUM_PATH pointing to a Chromium executable. Stop the development preview before running it.
The dashboard browser suite checks the settings workflows, chart ranges and keyboard focus, then navigates all 19 views at 320, 390, 820, 1440 and 2560 pixels. Set VALOR_SCREENSHOTS to an existing private directory to save each view during testing.

## Development storage and device history

Visitors & devices groups requests by a first-party browser cookie, browser family, OS family and device category. IP history is searchable. Inspect Device shows up to 50 player starts or changes with the signed-in profile when known. These entries live in the local SQLite analytics database and follow raw event retention. Guests, cleared cookies, different browsers, and cookie-restricted frames cannot be linked reliably to a physical person. An iframe open does not establish that someone watched a video. Historical IP-only IDs cannot be reliably split.
