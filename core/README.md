# The core of bbar

The core turns each event into a list of things to do and a new list to show, so
its tests need no window.

## Add a plugin

Every feature is a plugin: `apps`, `files`, `windows`, `clips`, `snippets`,
`bookmarks`, `processes`, `answers`, `web`, `scripts`, `timers`,
`emoji`, `system`, `workspaces` and `settings`. A new one is a
file in this folder with those of the functions in `plugin.blood` that it needs, and
its name in `plugins()` there. What it remembers is one field of `Bar`. With a
`title` it gets a switch in the settings. `web.blood` is a short one to start from.

For every letter the list starts empty, and each plugin adds its rows in order. A
plugin cannot see or change what another one did. It returns what should happen,
such as `run` or `copy`, and bbar does it. With `get` it asks a website, and the
answer comes later as an event that the plugin named.
