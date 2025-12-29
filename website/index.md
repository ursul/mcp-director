---
layout: home

hero:
  name: MCP Director
  text: Centralized Hub for MCP Servers
  tagline: Aggregate multiple MCP servers into a single endpoint for AI clients
  image:
    src: /logo.svg
    alt: MCP Director
  actions:
    - theme: brand
      text: Get Started
      link: /guide/installation
    - theme: alt
      text: View on GitHub
      link: https://github.com/ursul/mcp-director

features:
  - title: Aggregation
    details: Combine multiple MCP servers into one unified endpoint. Connect filesystem, GitHub, databases, and custom servers seamlessly.
  - title: Multiple Transports
    details: Support for STDIO and HTTP (SSE) transports. Works with Claude Desktop, Claude Code, Cursor, and other AI clients.
  - title: Access Control
    details: Flexible profiles with whitelist/blacklist patterns, rate limiting, and time-based restrictions.
  - title: Projects
    details: Organize servers into projects for different workflows. Switch contexts easily between work environments.
  - title: Web Interface
    details: Built-in dashboard for managing servers, viewing analytics, and monitoring requests in real-time.
  - title: Analytics
    details: Comprehensive logging of all requests with performance metrics stored in SQLite.
---

## Quick Start

### Installation

```bash
cargo install --path apps/mcp-director-cli
```

### Basic Usage

Configure your AI client to use MCP Director:

**Claude Desktop** (`claude_desktop_config.json`):
```json
{
  "mcpServers": {
    "director": {
      "command": "mcp-director",
      "args": ["serve"]
    }
  }
}
```

### Architecture

```
                           AI Clients
         ┌─────────────────────┼─────────────────────┐
         │                     │                     │
         ▼                     ▼                     ▼
┌─────────────────┐   ┌─────────────────┐   ┌─────────────────┐
│  Claude Desktop │   │   Claude Code   │   │     Cursor      │
│     (STDIO)     │   │     (STDIO)     │   │   (HTTP/SSE)    │
└────────┬────────┘   └────────┬────────┘   └────────┬────────┘
         │                     │                     │
         └─────────────────────┼─────────────────────┘
                               │
                  ┌────────────▼────────────┐
                  │      MCP Director       │
                  │  ┌───────────────────┐  │
                  │  │  Router + ACL     │  │
                  │  │  Profiles/Projects│  │
                  │  │  Web UI + API     │  │
                  │  └───────────────────┘  │
                  └────────────┬────────────┘
                               │
        ┌──────────────────────┼──────────────────────┐
        │                      │                      │
        ▼                      ▼                      ▼
┌───────────────┐      ┌───────────────┐      ┌───────────────┐
│  MCP Server   │      │  MCP Server   │      │  MCP Server   │
│  (filesystem) │      │   (github)    │      │   (custom)    │
└───────────────┘      └───────────────┘      └───────────────┘
```
