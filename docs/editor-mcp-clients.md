# Connect Codex, Claude, Cursor, or Gemini to the Editor

Connect a local AI client to the Windows Game Engine Editor using the Model Context Protocol (MCP).
The client can read the current authored selection, list scenes, find objects, look up asset metadata,
and search bundled Editor guides. The connection is read-only. Run the client and the Editor on the
same Windows PC.

## Get the connection from the Editor

1. Open your project in the installed or portable Editor. Stop Play and finish any grouped edit.
2. Click **Ask Agent** and expand **External MCP access** in the Agent drawer.
3. Click **Allow read access** and approve the Editor dialog.
4. Click **Copy Configuration**. If copying fails, expand **View configuration** and copy it there.

The copied JSON contains the packaged worker's `command` path, `args` with `--mcp`, and two values
under `env`, `GAME_ENGINE_MCP_PORT` and `GAME_ENGINE_MCP_TOKEN`. Keep the token in your personal
client settings, out of chat and source control. Keep the Editor's **Agent** drawer open while using
the connection. You can change the selection from **Hierarchy**.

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

## Verify and renew

1. Select an object in **Hierarchy**. Ask your client, “Use the Game Engine MCP server to tell me
   what object is selected and list its components.”
2. Clear the selection. Ask, “Use the Game Engine MCP server to find Editor help for framing a
   selection.” The client can use `editor.context` with that question or `knowledge.search` to
   retrieve cited help. The built-in Agent's optional `agent-knowledge.md` stays outside the
   external MCP search.

Access lasts **ten minutes**. Closing the Agent drawer, switching it to **Inspector**, or changing
projects ends it early. Use **Revoke access** to end it manually. If a call fails after access ends,
grant access again, update both the port and token in the same server entry, and restart or reload
that server. Confirm the executable path still points to the worker from your current Editor build.
