# Connect Codex, Claude, Cursor, or Gemini to the Editor

Connect a local AI client to the Windows Game Engine Editor using the Model Context Protocol (MCP).
Run the client and Editor on the same Windows PC. Read access includes the current selection and
eligible layouts, scene and asset metadata, project blueprints, shared document revisions, gameplay
check results and bundled help. You can also [enable proposals](#plan-and-propose-builder-changes).
Only the desktop user can apply a proposal or run gameplay checks.

## Get the connection from the Editor

1. Open your project in the installed or portable Editor. Stop Play and finish any grouped edit.
2. Click **Ask Agent** and expand **External MCP access** in the Agent drawer.
3. Click **Allow read access** and approve the Editor dialog.
4. Click **Copy Configuration**. If copying fails, expand **View configuration** and copy it there.

The copied JSON contains the packaged worker's `command` path, `args` with `--mcp`, and two values
under `env`, `GAME_ENGINE_MCP_PORT` and `GAME_ENGINE_MCP_TOKEN`. Keep the token in your personal
client settings, out of chat and source control. You can change the selection from **Hierarchy**.

## Codex

1. In the desktop app, open **Settings → MCP servers → Add server**.
2. Name the server `game_engine` and select **STDIO**. Use the copied `command` as the executable.
   Add `--mcp` as one argument and add both variables from `env` with their copied values.
3. Save and select **Restart**. Type `/mcp` in the composer and check for `game_engine`.

You can also add this entry to your personal `%USERPROFILE%\.codex\config.toml` on Windows,
then restart the client. If `game_engine` already exists, update that entry. Replace the example
path and the two environment values with the ones from the Editor. The single quotes around the
Windows path preserve its backslashes in TOML. [Codex MCP configuration](https://learn.chatgpt.com/docs/extend/mcp)

```toml
[mcp_servers.game_engine]
command = 'C:\Path\To\Editor\release\agent\authoring-agent-worker.exe'
args = ["--mcp"]

[mcp_servers.game_engine.env]
GAME_ENGINE_MCP_PORT = "PASTE_PORT"
GAME_ENGINE_MCP_TOKEN = "PASTE_TOKEN"
```

## Claude

1. In **Claude Desktop**, open your local `%APPDATA%\Claude\claude_desktop_config.json`. If
   **Settings → Developer → Edit Config** is available, it opens the file for you.
2. Add the copied object under `mcpServers.game_engine` using the [JSON example](#json-configuration).
3. Fully quit and reopen Claude Desktop. Use **+ → Connectors** in the composer to check for the
   server. [Claude Desktop local MCP](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop) · [MCP configuration file](https://modelcontextprotocol.io/docs/develop/connect-local-servers)

For **Claude Code** 2.1.327 or later, keep the Editor's copied JSON on the clipboard and run this
in PowerShell outside the Claude Code chat. Open Claude Code and use `/mcp` to check the server.
When renewing, remove the old entry with `claude mcp remove game_engine --scope user` before
running the add command again. [Claude Code JSON setup](https://code.claude.com/docs/en/mcp#add-mcp-servers-from-json-configuration)

```powershell
Get-Clipboard -Raw | claude mcp add-json --scope user game_engine -
```

## Cursor

The current Cursor desktop app is called **Grok Build** and still reads the same user configuration.
[Cursor announcement](https://forum.cursor.com/t/cursor-is-now-grok-build/179623)

1. Open or create `%USERPROFILE%\.cursor\mcp.json`.
2. Add the copied object under `mcpServers.game_engine` using the [JSON example](#json-configuration).
   Add `"type": "stdio"` inside the `game_engine` object alongside `command`.
3. Save, restart the desktop app, and check **Customize → MCPs** for `game_engine`.
   [Cursor and Grok Build MCP configuration](https://docs.grok.com/build/agents-window/mcp) · [MCP settings and logs](https://docs.grok.com/build/agents-window/help/customization/mcp)

## Gemini

For a personal Google account, use **Google Antigravity** and select a Gemini model. Google moved
consumer Gemini CLI access to Antigravity in June 2026. [Google's Gemini CLI transition](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/)

1. In the **Antigravity desktop app**, open **Customizations → Installed → MCP Servers** and
   choose **Copy Config File Path**.
2. Open that file and add the copied Editor object under `mcpServers.game_engine` using the
   [JSON example](#json-configuration).
3. Reload the app if the server has not appeared. For an existing server, use **⋮ → Restart** next
   to its entry. [Antigravity MCP setup](https://antigravity.google/docs/mcp)

In **Antigravity CLI**, use `%USERPROFILE%\.gemini\config\mcp_config.json` and reload from `/mcp`.
If you still use **Gemini CLI** with a supported account or API key, use
`%USERPROFILE%\.gemini\settings.json`, restart Gemini CLI, and check `/mcp`.
[Antigravity CLI migration](https://antigravity.google/docs/cli/gcli-migration) · [Gemini CLI MCP configuration](https://geminicli.com/docs/tools/mcp-server/)

## JSON configuration

The Editor copies one server object. Put it inside the client's existing `mcpServers` object under
`game_engine`, keeping any other settings and servers. If the file is empty, use this as the starting
shape. Copy the actual worker path, port, and token from the Editor. Keep the JSON escaping the Editor
provides for the Windows path.

```json
{
  "mcpServers": {
    "game_engine": {
      "command": "C:\\Path\\To\\Editor\\release\\agent\\authoring-agent-worker.exe",
      "args": ["--mcp"],
      "env": {
        "GAME_ENGINE_MCP_PORT": "PASTE_PORT",
        "GAME_ENGINE_MCP_TOKEN": "PASTE_TOKEN"
      }
    }
  }
}
```

## Plan and propose builder changes

1. For a document-driven plan, open **Game Builder → Design**, validate and save a
   [design or story document](editor-workspace.md#plan-from-a-design-document). Use **Share with AI**
   to share its saved revision. To allow submissions, choose **Game Builder → Setup → MCP proposals →
   Allow proposals**. Leave it disabled if you only need a plan or a preview.
2. Connect the client. Ask for `setup.profiles` and `project.readiness` first. For a survival village,
   call `project.plan` with the following arguments.

   ```json
   {"profile":"survival","starter":"village"}
   ```

   Use `map` for the profile default, or choose `forest`, `village` or `crossroads`. The Crossroads
   world starter generates the map. Start with the [Crossroads project](windows-editor-quickstart.md#play-crossroads)
   in the desktop Editor for the quest, actors and design documents.

   For a shared document, add its `id` and `expected_hash` from `design.list`. Use `tasks.list`
   or `tasks.verify` to read progress, `waiting_for` prerequisites, `missing` evidence and each task's
   `action`. By default the plan considers eligible links across task pages even when `offset` changes
   the returned page. Include `task_id` with `id` and `expected_hash` to focus `project.plan` on one
   task's setup links and dependencies.
3. Follow the returned next step. Preview the world before preparing the player when starting
   from empty terrain. Stop after each proposal and wait for the user's decision.

   | Requested change | Preview and submit |
   | --- | --- |
   | World | Send the suggested starter to `world.preview`. Poll `world.preview.status` with the returned `job_id`. Pass that ID, the completed `preview_hash` and a brief `summary` to `world.propose`. |
   | Game setup | Send the returned `setup` object as `draft` to `setup.preview`. Repeat the same arguments with the `preview_hash` and a `summary` in `setup.propose`. |
   | Design text | Read the current shared version with `design.read`. Send the `id`, `expected_hash`, replacement `markdown` and a `summary` to `design.propose`. |
   | Task completion | When `action` is `accept`, verify the acceptance criteria, then send `id`, `expected_hash`, `task_id` and a `summary` of the evidence to `tasks.propose`. The Editor rechecks evidence on approval. |

4. In **Game Builder → Setup → MCP proposals**, choose **Refresh → Review proposal**. For a world,
   **World Builder → Review → Refresh proposals** also works. Check the preview and either accept the
   change or choose **Decline**. The Editor accepts one pending proposal at a time. Request a fresh
   plan after each applied change. Reconnect if the grant expired and share any revised text again.
5. Use **Run gameplay checks** in the Editor. The client can call `project.checks` to read the
   [latest evidence](editor-workspace.md#run-gameplay-checks). If the results are missing or stale,
   rerun the checks in the Editor. Read any suggested fix, then refresh the plan. Approval of a
   completion saves a private document revision. Share the revision again before continuing from it.
   Saving or unsharing the document cancels a pending proposal to edit it. If an Expedition check
   fails, inspect the full diagnostic in the desktop Editor.

## Verify and renew

1. Select an object in **Hierarchy**. Ask your client, “Use the Game Engine MCP server to tell me
   what object is selected and list its components.”
2. Clear the selection. Ask, “Use the Game Engine MCP server to find Editor help for framing a
   selection.” The client can use `editor.context` with that question or `knowledge.search` to
   retrieve cited help. The built-in Agent's optional `agent-knowledge.md` stays outside the
   external MCP search.

Access lasts **ten minutes**. Switching to Game Builder or World Builder for review keeps the grant
active. Starting Play, returning to the Scene Inspector or leaving the workspace ends it early.
Use **Revoke MCP access** in the toolbar or **Revoke access** in the Agent drawer to disconnect
immediately. Ending the grant also invalidates any pending proposal. If a call fails after access ends,
grant access again, update both the port and token in the same server entry, and restart or reload
that server. Confirm the executable path still points to the worker from your current Editor build.
