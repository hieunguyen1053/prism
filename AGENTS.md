# Prism development

Use scripts/prism check, scripts/prism test, scripts/prism build, scripts/prism run or scripts/prism package. This wrapper handles disk maintenance before and after each operation. Prefer check for short iterations. Run scripts/disk-maintenance.sh auto at the end of each stage. Review usage with status or preview a full cleanup with dry-run.

Keep builds in this checkout's target and .work. Never clean other projects, global caches, toolchains, source, user data or dist. Keep the last packaged app in dist. If a build is running, defer cleanup until it finishes. If an interrupted build left a lock, confirm the recorded process is gone before removing the lock.

Lumen commit 4f69a8a is the read-only reference. The UI, business logic, agent loop, tool execution and document readers run in Rust and GPUI. Use Python only for development tools outside the app. Never bundle a Python runtime. The sparse Codex checkout under .work/references is reference material only. Do not include Electron, Node, or a webview in the app.

# Website and documentation

Maintain English user guides in docs/ as Markdown. Update affected guides in the same PR as each user-facing change. Keep README.md focused on the overview, downloads and quick build instructions. Follow docs/development/writing-documentation.md for new pages and release status. The website/ Node.js tooling builds only the static site and stays separate from desktop packaging. Run npm ci, npm run check, npm run build, npm test and npm run test:browser in website/ for site changes.
