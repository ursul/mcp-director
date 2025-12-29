<script lang="ts">
    import { onMount, onDestroy } from 'svelte';
    import { getConfig } from '$lib/api';
    import { Link2, AlertCircle, Loader2, Filter, Copy, Check } from 'lucide-svelte';

    let configData = null;
    let loading = true;
    let error = '';
    let selectedProject = '';
    let selectedProfile = '';
    let endpoints = [];
    let accessNotice = '';
    let baseUrl = '';
    let httpEndpoint = '';
    let sseEndpoint = '';
    let stdioArgs = null;
    let clientGuides = {};
    let otherClientOptions = [];
    let activeClientTab = 'cursor';
    let selectedOtherClient = '';
    let activeGuide = null;
    let copiedKey = '';
    let copyTimeoutId = null;

    const primaryClientTabs = [
        { id: 'cursor', label: 'Cursor' },
        { id: 'claude-code', label: 'Claude Code' },
        { id: 'vs-code', label: 'VS Code' },
        { id: 'codex', label: 'Codex' },
        { id: 'windsurf', label: 'Windsurf' },
        { id: 'gemini-cli', label: 'Gemini CLI' },
        { id: 'other', label: 'Other tools' }
    ];

    function buildQuery(params) {
        const entries = Object.entries(params).filter(([, value]) => value);
        if (entries.length === 0) {
            return '';
        }
        return `?${entries.map(([key, value]) => `${encodeURIComponent(key)}=${encodeURIComponent(value)}`).join('&')}`;
    }

    function buildEndpoint(baseUrl, path, params) {
        return `${baseUrl}${path}${buildQuery(params)}`;
    }

    function formatParams(params) {
        const entries = Object.entries(params).filter(([, value]) => value);
        if (entries.length === 0) {
            return 'None';
        }
        return entries.map(([key, value]) => `${key}=${value}`).join(', ');
    }

    function resolveProfileAccess(profileConfig, projectName) {
        if (!profileConfig) {
            return { allowed: true, message: '' };
        }
        const allowAll = profileConfig.allow_all_servers ?? true;
        if (!projectName) {
            if (allowAll) {
                return { allowed: true, message: '' };
            }
            return { allowed: false, message: 'Profile requires a project selection.' };
        }
        if (allowAll) {
            return { allowed: true, message: '' };
        }
        const allowedProjects = profileConfig.allowed_projects ?? [];
        if (allowedProjects.includes(projectName)) {
            return { allowed: true, message: '' };
        }
        return { allowed: false, message: `Profile does not allow project ${projectName}.` };
    }

    function formatJson(value) {
        return JSON.stringify(value, null, 2);
    }

    function formatTomlArray(values) {
        return `[${values.map((value) => `"${String(value).replace(/\\\\/g, '\\\\\\\\').replace(/"/g, '\\"')}"`).join(', ')}]`;
    }

    function escapeHtml(value) {
        return String(value)
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;')
            .replace(/'/g, '&#39;');
    }

    function highlightJson(code) {
        const tokenRegex =
            /"(?:\\.|[^"\\])*"|\btrue\b|\bfalse\b|\bnull\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;
        let result = '';
        let lastIndex = 0;
        let match;
        while ((match = tokenRegex.exec(code)) !== null) {
            const token = match[0];
            result += escapeHtml(code.slice(lastIndex, match.index));
            let className = 'code-token-string';
            if (token.startsWith('"')) {
                const rest = code.slice(match.index + token.length);
                if (/^\s*:/.test(rest)) {
                    className = 'code-token-key';
                }
            } else if (token === 'true' || token === 'false') {
                className = 'code-token-boolean';
            } else if (token === 'null') {
                className = 'code-token-null';
            } else {
                className = 'code-token-number';
            }
            result += `<span class="${className}">${escapeHtml(token)}</span>`;
            lastIndex = match.index + token.length;
        }
        result += escapeHtml(code.slice(lastIndex));
        return result;
    }

    function highlightTomlValue(value) {
        const tokenRegex = /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\btrue\b|\bfalse\b|-?\d+(?:\.\d+)?/g;
        let result = '';
        let lastIndex = 0;
        let match;
        while ((match = tokenRegex.exec(value)) !== null) {
            const token = match[0];
            result += escapeHtml(value.slice(lastIndex, match.index));
            let className = 'code-token-string';
            if (token === 'true' || token === 'false') {
                className = 'code-token-boolean';
            } else if (!token.startsWith('"') && !token.startsWith("'")) {
                className = 'code-token-number';
            }
            result += `<span class="${className}">${escapeHtml(token)}</span>`;
            lastIndex = match.index + token.length;
        }
        result += escapeHtml(value.slice(lastIndex));
        return result;
    }

    function highlightToml(code) {
        return code
            .split('\n')
            .map((line) => {
                const trimmed = line.trim();
                if (!trimmed) {
                    return escapeHtml(line);
                }
                if (trimmed.startsWith('[') && trimmed.endsWith(']')) {
                    return `<span class="code-token-section">${escapeHtml(line)}</span>`;
                }
                const eqIndex = line.indexOf('=');
                if (eqIndex === -1) {
                    return escapeHtml(line);
                }
                const keyPart = line.slice(0, eqIndex);
                const valuePart = line.slice(eqIndex + 1);
                return `${escapeHtml(keyPart)}<span class="code-token-operator">=</span>${highlightTomlValue(
                    valuePart
                )}`;
            })
            .join('\n');
    }

    function highlightShell(code) {
        return code
            .split('\n')
            .map((line) => {
                const trimmed = line.trimStart();
                if (!trimmed) {
                    return '';
                }
                if (trimmed.startsWith('#')) {
                    return `<span class="code-token-comment">${escapeHtml(line)}</span>`;
                }
                const leadingWhitespace = line.slice(0, line.length - trimmed.length);
                const firstSpaceIndex = trimmed.search(/\s/);
                const command = firstSpaceIndex === -1 ? trimmed : trimmed.slice(0, firstSpaceIndex);
                const rest = firstSpaceIndex === -1 ? '' : trimmed.slice(firstSpaceIndex);
                const restRegex = /"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|--[\w-]+/g;
                let restResult = '';
                let lastIndex = 0;
                let match;
                while ((match = restRegex.exec(rest)) !== null) {
                    const token = match[0];
                    restResult += escapeHtml(rest.slice(lastIndex, match.index));
                    const className = token.startsWith('--') ? 'code-token-flag' : 'code-token-string';
                    restResult += `<span class="${className}">${escapeHtml(token)}</span>`;
                    lastIndex = match.index + token.length;
                }
                restResult += escapeHtml(rest.slice(lastIndex));
                return `${escapeHtml(leadingWhitespace)}<span class="code-token-command">${escapeHtml(
                    command
                )}</span>${restResult}`;
            })
            .join('\n');
    }

    function highlightCode(code, language = '') {
        const normalized = language.toLowerCase();
        if (normalized === 'json') {
            return highlightJson(code);
        }
        if (normalized === 'toml') {
            return highlightToml(code);
        }
        if (normalized === 'bash' || normalized === 'sh' || normalized === 'shellscript') {
            return highlightShell(code);
        }
        return escapeHtml(code);
    }

    async function copySection(code, key) {
        if (!code) {
            return;
        }
        const text = String(code);
        let copied = false;

        if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
            try {
                await navigator.clipboard.writeText(text);
                copied = true;
            } catch {
                copied = false;
            }
        }

        if (!copied && typeof document !== 'undefined') {
            const textarea = document.createElement('textarea');
            textarea.value = text;
            textarea.setAttribute('readonly', '');
            textarea.style.position = 'fixed';
            textarea.style.opacity = '0';
            document.body.appendChild(textarea);
            textarea.select();
            try {
                copied = document.execCommand('copy');
            } catch {
                copied = false;
            }
            document.body.removeChild(textarea);
        }

        if (copied) {
            copiedKey = key;
            if (copyTimeoutId) {
                clearTimeout(copyTimeoutId);
            }
            copyTimeoutId = setTimeout(() => {
                copiedKey = '';
                copyTimeoutId = null;
            }, 1500);
        }
    }

    function buildClientGuides() {
        const serverId = 'mcp-director';
        const remoteUrl =
            httpEndpoint ||
            sseEndpoint ||
            (baseUrl ? `${baseUrl}/mcp` : 'http://127.0.0.1:3000/mcp');
        const stdioArgsValue = stdioArgs && stdioArgs.length > 0 ? stdioArgs : ['connect'];
        const stdioConfig = { command: 'mcp-director', args: stdioArgsValue };
        const stdioCommand = ['mcp-director', ...stdioArgsValue].join(' ');
        const localNote = 'Requires MCP Director daemon running (mcp-director serve --no-stdio).';

        const makeMcpServersRemote = (urlKey = 'url', extra = {}) =>
            formatJson({
                mcpServers: {
                    [serverId]: {
                        [urlKey]: remoteUrl,
                        ...extra
                    }
                }
            });
        const makeMcpServersLocal = (extra = {}) =>
            formatJson({
                mcpServers: {
                    [serverId]: {
                        ...stdioConfig,
                        ...extra
                    }
                }
            });

        const guides = {
            cursor: {
                label: 'Cursor',
                intro: [
                    'Go to: Settings -> Cursor Settings -> MCP -> Add new global MCP server.',
                    'In Cursor 1.0+, you can also edit ~/.cursor/mcp.json.'
                ],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('url')
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'claude-code': {
                label: 'Claude Code',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'bash',
                        code: `claude mcp add --transport http ${serverId} ${remoteUrl}`
                    },
                    {
                        title: 'STDIO',
                        language: 'bash',
                        code: `claude mcp add ${serverId} -- ${stdioCommand}`,
                        note: localNote
                    }
                ]
            },
            'vs-code': {
                label: 'VS Code',
                intro: ['Add to your VS Code MCP config:'],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: formatJson({
                            mcp: {
                                servers: {
                                    [serverId]: {
                                        type: 'http',
                                        url: remoteUrl
                                    }
                                }
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            mcp: {
                                servers: {
                                    [serverId]: {
                                        type: 'stdio',
                                        ...stdioConfig
                                    }
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            windsurf: {
                label: 'Windsurf',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('serverUrl')
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'gemini-cli': {
                label: 'Gemini CLI',
                intro: ['Open ~/.gemini/settings.json and add:'],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('httpUrl', {
                            headers: {
                                Accept: 'application/json, text/event-stream'
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            codex: {
                label: 'Codex',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'toml',
                        code: `[mcp_servers.${serverId}]\nurl = "${remoteUrl}"`
                    },
                    {
                        title: 'STDIO',
                        language: 'toml',
                        code: `[mcp_servers.${serverId}]\ncommand = "mcp-director"\nargs = ${formatTomlArray(
                            stdioArgsValue
                        )}`,
                        note: localNote
                    }
                ]
            },
            amp: {
                label: 'Amp',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'bash',
                        code: `amp mcp add ${serverId} ${remoteUrl}`
                    }
                ]
            },
            cline: {
                label: 'Cline',
                intro: [
                    'Install through the Cline MCP Server Marketplace, or manually edit the configuration.'
                ],
                steps: [
                    'Open Cline.',
                    'Open the menu and select MCP Servers.',
                    'Search for MCP Director in the Marketplace tab.',
                    'Click Install.'
                ],
                sections: [
                    {
                        title: 'Manual Configuration',
                        language: 'json',
                        code: makeMcpServersRemote('url', {
                            type: 'streamableHttp',
                            headers: {
                                Authorization: 'Bearer YOUR_TOKEN'
                            }
                        })
                    }
                ]
            },
            zed: {
                label: 'Zed',
                intro: ['Install via Zed Extensions or add to settings.json:'],
                sections: [
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            context_servers: {
                                'MCP Director': {
                                    source: 'custom',
                                    ...stdioConfig
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            'augment-code': {
                label: 'Augment Code',
                intro: ['You can add MCP Director via the UI or by editing config.'],
                steps: [
                    'Open Augment Code settings.',
                    'Go to Tools.',
                    'Click + Add MCP.',
                    `Enter command: ${stdioCommand}.`,
                    'Name: MCP Director.'
                ],
                sections: [
                    {
                        title: 'Manual Configuration',
                        language: 'json',
                        code: formatJson({
                            'augment.advanced': {
                                mcpServers: [
                                    {
                                        name: serverId,
                                        ...stdioConfig
                                    }
                                ]
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            'roo-code': {
                label: 'Roo Code',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('url', {
                            type: 'streamable-http'
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'kilo-code': {
                label: 'Kilo Code',
                intro: [
                    'Kilo Code supports global and project-level MCP configuration.',
                    'Project-level config is stored in .kilocode/mcp.json.'
                ],
                steps: [
                    'Open Kilo Code.',
                    'Go to Settings -> MCP Servers.',
                    'Add HTTP Server (Streamable HTTP Transport).',
                    `Set URL: ${remoteUrl}.`
                ],
                sections: [
                    {
                        title: 'Manual Configuration (.kilocode/mcp.json)',
                        language: 'json',
                        code: makeMcpServersRemote('url', {
                            type: 'streamable-http',
                            headers: {
                                Authorization: 'Bearer YOUR_TOKEN'
                            },
                            alwaysAllow: [],
                            disabled: false
                        })
                    }
                ]
            },
            'google-antigravity': {
                label: 'Google Antigravity',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('serverUrl')
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'claude-desktop': {
                label: 'Claude Desktop',
                intro: [
                    'HTTP:',
                    'Settings -> Connectors -> Add Custom Connector',
                    `Name: MCP Director`,
                    `URL: ${remoteUrl}`
                ],
                sections: [
                    {
                        title: 'STDIO (claude_desktop_config.json)',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            opencode: {
                label: 'Opencode',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: formatJson({
                            mcp: {
                                [serverId]: {
                                    type: 'remote',
                                    url: remoteUrl,
                                    enabled: true
                                }
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            mcp: {
                                [serverId]: {
                                    type: 'local',
                                    command: ['mcp-director', ...stdioArgsValue],
                                    enabled: true
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            'jetbrains-ai-assistant': {
                label: 'JetBrains AI Assistant',
                steps: [
                    'Go to Settings -> Tools -> AI Assistant -> Model Context Protocol (MCP).',
                    'Click + Add.',
                    'Select As JSON from the dropdown.'
                ],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            kiro: {
                label: 'Kiro',
                steps: ['Navigate to Kiro -> MCP Servers.', 'Click + Add.'],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: formatJson({
                            mcpServers: {
                                'MCP Director': {
                                    ...stdioConfig,
                                    env: {},
                                    disabled: false,
                                    autoApprove: []
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            trae: {
                label: 'Trae',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('url')
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'lm-studio': {
                label: 'LM Studio',
                intro: ['Program -> Install -> Edit mcp.json:'],
                sections: [
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            mcpServers: {
                                'MCP Director': {
                                    ...stdioConfig
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            'visual-studio-2022': {
                label: 'Visual Studio 2022',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: formatJson({
                            inputs: [],
                            servers: {
                                [serverId]: {
                                    type: 'http',
                                    url: remoteUrl
                                }
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            mcp: {
                                servers: {
                                    [serverId]: {
                                        type: 'stdio',
                                        ...stdioConfig
                                    }
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            crush: {
                label: 'Crush',
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: formatJson({
                            $schema: 'https://charm.land/crush.json',
                            mcp: {
                                [serverId]: {
                                    type: 'http',
                                    url: remoteUrl
                                }
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            $schema: 'https://charm.land/crush.json',
                            mcp: {
                                [serverId]: {
                                    type: 'stdio',
                                    ...stdioConfig
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            boltai: {
                label: 'BoltAI',
                intro: ['Open Settings -> Plugins, then add:'],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'rovo-dev-cli': {
                label: 'Rovo Dev CLI',
                intro: ['Edit your config:', 'acli rovodev mcp'],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('url')
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            zencoder: {
                label: 'Zencoder',
                steps: [
                    'Open the Zencoder menu.',
                    'Select Agent tools.',
                    'Click Add custom MCP.'
                ],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: formatJson({
                            command: 'mcp-director',
                            args: stdioArgsValue
                        }),
                        note: localNote
                    }
                ]
            },
            'qodo-gen': {
                label: 'Qodo Gen',
                steps: [
                    'Open the Qodo Gen chat panel.',
                    'Click Connect more tools.',
                    'Click + Add new MCP.'
                ],
                sections: [
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    },
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('url')
                    }
                ]
            },
            'qwen-coder': {
                label: 'Qwen Coder',
                intro: [
                    'Open ~/.qwen/settings.json and add to the mcpServers object.',
                    'If mcpServers does not exist, create it.'
                ],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: makeMcpServersRemote('httpUrl', {
                            headers: {
                                Accept: 'application/json, text/event-stream'
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'perplexity-desktop': {
                label: 'Perplexity Desktop',
                steps: [
                    'Navigate to Perplexity -> Settings -> Connectors.',
                    'Click Add Connector -> Advanced.',
                    'Server Name: MCP Director.'
                ],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: formatJson({
                            args: stdioArgsValue,
                            command: 'mcp-director',
                            env: {}
                        }),
                        note: localNote
                    }
                ]
            },
            warp: {
                label: 'Warp',
                steps: [
                    'Navigate to Settings -> AI -> Manage MCP servers.',
                    'Click + Add.'
                ],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: formatJson({
                            'MCP Director': {
                                command: 'mcp-director',
                                args: stdioArgsValue,
                                env: {},
                                working_directory: null,
                                start_on_launch: true
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            'copilot-coding-agent': {
                label: 'Copilot Coding Agent',
                intro: [
                    'Add the following to your Copilot configuration:',
                    'Repository -> Settings -> Copilot -> Coding agent -> MCP configuration'
                ],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: formatJson({
                            mcpServers: {
                                [serverId]: {
                                    type: 'http',
                                    url: remoteUrl
                                }
                            }
                        })
                    }
                ]
            },
            'copilot-cli': {
                label: 'Copilot CLI',
                intro: [
                    'Open ~/.copilot/mcp-config.json and add to the mcpServers object.',
                    'If the file does not exist, create it.'
                ],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'json',
                        code: formatJson({
                            mcpServers: {
                                [serverId]: {
                                    type: 'http',
                                    url: remoteUrl
                                }
                            }
                        })
                    },
                    {
                        title: 'STDIO',
                        language: 'json',
                        code: formatJson({
                            mcpServers: {
                                [serverId]: {
                                    type: 'local',
                                    command: 'mcp-director',
                                    args: stdioArgsValue
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            'amazon-q-developer-cli': {
                label: 'Amazon Q Developer CLI',
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: makeMcpServersLocal(),
                        note: localNote
                    }
                ]
            },
            'windows-configuration': {
                label: 'Windows Configuration',
                intro: ['On Windows, use cmd with /c:'],
                sections: [
                    {
                        title: 'Configuration',
                        language: 'json',
                        code: formatJson({
                            mcpServers: {
                                [serverId]: {
                                    command: 'cmd',
                                    args: ['/c', 'mcp-director', ...stdioArgsValue],
                                    disabled: false,
                                    autoApprove: []
                                }
                            }
                        }),
                        note: localNote
                    }
                ]
            },
            factory: {
                label: 'Factory',
                intro: [
                    'Factory supports MCP servers through its CLI.',
                    'See https://docs.factory.ai/cli/configuration/mcp for more info.'
                ],
                sections: [
                    {
                        title: 'HTTP',
                        language: 'sh',
                        code: `droid mcp add ${serverId} ${remoteUrl} --type http`
                    },
                    {
                        title: 'STDIO',
                        language: 'sh',
                        code: `droid mcp add ${serverId} "${stdioCommand}"`,
                        note: localNote
                    }
                ]
            },
            emdash: {
                label: 'Emdash',
                intro: [
                    'Emdash can toggle MCP support, but does not modify client configs.',
                    'Configure your coding agent to connect to MCP Director using one of the guides above.',
                    'See https://github.com/generalaction/emdash for details.'
                ],
                sections: []
            }
        };

        clientGuides = guides;

        const primaryIds = new Set(primaryClientTabs.filter((tab) => tab.id !== 'other').map((tab) => tab.id));
        otherClientOptions = Object.entries(guides)
            .filter(([id]) => !primaryIds.has(id))
            .map(([id, guide]) => ({ id, label: guide.label }))
            .sort((a, b) => a.label.localeCompare(b.label));
        if (!selectedOtherClient || !otherClientOptions.some((option) => option.id === selectedOtherClient)) {
            selectedOtherClient = otherClientOptions[0]?.id || '';
        }
        if (!primaryIds.has(activeClientTab) && activeClientTab !== 'other') {
            activeClientTab = primaryClientTabs[0].id;
        }
    }

    function updateEndpoints() {
        if (!configData) {
            return;
        }
        const host = configData.settings?.http?.host || '127.0.0.1';
        const port = configData.settings?.http?.port ?? 3000;
        baseUrl = `http://${host}:${port}`;
        const profileConfig = selectedProfile ? configData.profiles?.[selectedProfile] : null;
        const access = resolveProfileAccess(profileConfig, selectedProject);
        accessNotice = access.allowed ? '' : access.message;
        if (!access.allowed) {
            endpoints = [];
            httpEndpoint = '';
            sseEndpoint = '';
            stdioArgs = null;
            buildClientGuides();
            return;
        }

        const params = {
            project: selectedProject || '',
            profile: selectedProfile || ''
        };

        endpoints = [
            {
                type: 'SSE',
                method: 'GET',
                url: buildEndpoint(baseUrl, '/sse', params),
                params: formatParams(params)
            },
            {
                type: 'HTTP',
                method: 'POST',
                url: buildEndpoint(baseUrl, '/mcp', params),
                params: formatParams(params)
            }
        ];

        stdioArgs = ['connect'];
        if (selectedProject) {
            stdioArgs.push('--project', selectedProject);
        }
        if (selectedProfile) {
            stdioArgs.push('--profile', selectedProfile);
        }
        endpoints.push({
            type: 'STDIO',
            method: 'CLI',
            url: `mcp-director ${stdioArgs.join(' ')}`,
            params: formatParams(params),
            note: 'Requires daemon: mcp-director serve --no-stdio'
        });

        httpEndpoint = endpoints.find((endpoint) => endpoint.type === 'HTTP')?.url || '';
        sseEndpoint = endpoints.find((endpoint) => endpoint.type === 'SSE')?.url || '';
        buildClientGuides();
    }

    async function loadData() {
        loading = true;
        error = '';
        try {
            const resp = await getConfig();
            if (resp?.status === 'unauthorized') {
                return;
            }
            if (!resp || resp.status !== 'ok') {
                throw new Error(resp?.message || 'Failed to load configuration');
            }
            configData = resp.config;
            updateEndpoints();
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            loading = false;
        }
    }

    $: if (configData) {
        updateEndpoints();
    }

    $: activeGuide =
        activeClientTab === 'other' ? clientGuides[selectedOtherClient] : clientGuides[activeClientTab];

    onDestroy(() => {
        if (copyTimeoutId) {
            clearTimeout(copyTimeoutId);
        }
    });

    onMount(loadData);
</script>

<svelte:head>
    <title>Endpoints | MCP Director</title>
</svelte:head>

<div class="space-y-8">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Endpoints</h1>
        <p class="mt-2 text-sm text-gray-600">Generate connection endpoints based on project and profile access.</p>
    </header>

    {#if error}
        <div class="bg-red-50 border-l-4 border-red-400 p-4 rounded-md animate-in fade-in slide-in-from-top-1">
            <div class="flex">
                <AlertCircle class="text-red-400 h-5 w-5" />
                <div class="ml-3">
                    <p class="text-sm text-red-700 font-medium">{error}</p>
                </div>
            </div>
        </div>
    {/if}

    <div class="bg-white shadow-sm rounded-xl border border-gray-200 p-4 flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
        <div class="flex items-center text-sm font-semibold text-gray-700">
            <Filter size={16} class="mr-2 text-indigo-500" />
            Filter endpoints
        </div>
        <div class="flex flex-col gap-3 sm:flex-row sm:items-center">
            <label class="text-sm text-gray-600 flex flex-col sm:flex-row sm:items-center gap-2">
                Project
                <select bind:value={selectedProject} class="rounded-lg border-gray-300 px-3 py-2 text-sm shadow-sm">
                    <option value="">Main endpoint (no project)</option>
                    {#each Object.keys(configData?.projects || {}).sort() as project}
                        <option value={project}>{project}</option>
                    {/each}
                </select>
            </label>
            <label class="text-sm text-gray-600 flex flex-col sm:flex-row sm:items-center gap-2">
                Profile
                <select bind:value={selectedProfile} class="rounded-lg border-gray-300 px-3 py-2 text-sm shadow-sm">
                    <option value="">No profile</option>
                    {#each Object.keys(configData?.profiles || {}).sort() as profile}
                        <option value={profile}>{profile}</option>
                    {/each}
                </select>
            </label>
        </div>
    </div>

    {#if loading}
        <div class="flex items-center justify-center py-12">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={24} />
            <span class="text-gray-600 font-medium">Loading endpoints...</span>
        </div>
    {:else}
        {#if accessNotice}
            <div class="bg-amber-50 border-l-4 border-amber-400 p-4 rounded-md animate-in fade-in slide-in-from-top-1">
                <div class="flex">
                    <AlertCircle class="text-amber-400 h-5 w-5" />
                    <div class="ml-3">
                        <p class="text-sm text-amber-700 font-medium">{accessNotice}</p>
                    </div>
                </div>
            </div>
        {:else if endpoints.length === 0}
            <div class="text-center py-12 bg-white rounded-xl border border-dashed border-gray-300">
                <Link2 size={40} class="mx-auto text-gray-400 mb-3" />
                <h3 class="text-lg font-medium text-gray-900">No endpoints available</h3>
                <p class="text-gray-500 mt-2">Adjust the filters or check profile access rules.</p>
            </div>
        {:else}
            <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
                <table class="min-w-full divide-y divide-gray-200">
                    <thead class="bg-gray-50">
                        <tr>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Type</th>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Method</th>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Endpoint</th>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Note</th>
                        </tr>
                    </thead>
                    <tbody class="bg-white divide-y divide-gray-200">
                        {#each endpoints as endpoint}
                            <tr class="hover:bg-gray-50 transition-colors">
                                <td class="px-6 py-4 whitespace-nowrap text-sm text-gray-900 font-semibold">
                                    <div class="flex items-center">
                                        <Link2 size={14} class="mr-2 text-indigo-500" />
                                        {endpoint.type}
                                    </div>
                                </td>
                                <td class="px-6 py-4 whitespace-nowrap text-sm text-gray-600">{endpoint.method}</td>
                                <td class="px-6 py-4 text-sm text-gray-600 font-mono break-all">{endpoint.url}</td>
                                <td class="px-6 py-4 text-sm text-gray-500 text-xs">{endpoint.note || '—'}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}

        <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
            <div class="px-6 py-4 border-b border-gray-200 flex items-center text-sm font-semibold text-gray-700">
                <Link2 size={16} class="mr-2 text-indigo-500" />
                Client setup
            </div>
            <div class="px-6 py-5 space-y-6">
                <div class="flex flex-wrap gap-2">
                    {#each primaryClientTabs as tab}
                        <button
                            type="button"
                            class={`px-3 py-1.5 rounded-full text-sm font-semibold border transition ${
                                activeClientTab === tab.id
                                    ? 'bg-indigo-600 text-white border-indigo-600'
                                    : 'bg-white text-gray-600 border-gray-300 hover:border-indigo-300 hover:text-indigo-600'
                            }`}
                            on:click={() => (activeClientTab = tab.id)}
                        >
                            {tab.label}
                        </button>
                    {/each}
                </div>

                {#if activeClientTab === 'other'}
                    <div class="flex flex-col gap-2 sm:flex-row sm:items-center">
                        <span class="text-sm text-gray-600">Choose tool</span>
                        <select bind:value={selectedOtherClient} class="rounded-lg border-gray-300 px-3 py-2 text-sm shadow-sm">
                            {#each otherClientOptions as option}
                                <option value={option.id}>{option.label}</option>
                            {/each}
                        </select>
                    </div>
                {/if}

                {#if activeGuide}
                    <div class="space-y-4">
                        {#if activeGuide.intro}
                            {#each activeGuide.intro as line}
                                <p class="text-sm text-gray-600">{line}</p>
                            {/each}
                        {/if}

                        {#if activeGuide.steps}
                            <ol class="list-decimal list-inside text-sm text-gray-600 space-y-1">
                                {#each activeGuide.steps as step}
                                    <li>{step}</li>
                                {/each}
                            </ol>
                        {/if}

                        {#if activeGuide.sections && activeGuide.sections.length > 0}
                            <div class="space-y-4">
                                {#each activeGuide.sections as section, index}
                                    {@const sectionKey = `${activeGuide?.label || activeClientTab}-${section.title}-${index}`}
                                    <div class="rounded-lg border border-gray-200 overflow-hidden">
                                        <div class="px-4 py-2 bg-gray-50 text-xs font-semibold text-gray-500 uppercase flex items-center justify-between">
                                            <span>{section.title}</span>
                                            <div class="flex items-center gap-2">
                                                {#if section.language}
                                                    <span class="text-[11px] text-gray-400">{section.language}</span>
                                                {/if}
                                                <button
                                                    type="button"
                                                    class="p-1 rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100 transition"
                                                    aria-label="Copy code"
                                                    title="Copy code"
                                                    on:click={() => copySection(section.code, sectionKey)}
                                                >
                                                    {#if copiedKey === sectionKey}
                                                        <Check size={14} />
                                                    {:else}
                                                        <Copy size={14} />
                                                    {/if}
                                                </button>
                                            </div>
                                        </div>
                                        {#if section.note}
                                            <div class="px-4 pt-3 text-xs text-amber-600">{section.note}</div>
                                        {/if}
                                        <pre class="p-4 text-sm font-mono text-gray-800 whitespace-pre-wrap overflow-auto"><code>{@html highlightCode(section.code, section.language)}</code></pre>
                                    </div>
                                {/each}
                            </div>
                        {:else}
                            <p class="text-sm text-gray-500">No code snippet available.</p>
                        {/if}
                    </div>
                {:else}
                    <p class="text-sm text-gray-500">Select a tool to see setup instructions.</p>
                {/if}
            </div>
        </section>
    {/if}
</div>

<style>
    :global(.code-token-key) {
        color: #1d4ed8;
    }
    :global(.code-token-string) {
        color: #15803d;
    }
    :global(.code-token-number) {
        color: #b45309;
    }
    :global(.code-token-boolean) {
        color: #be123c;
    }
    :global(.code-token-null) {
        color: #6b7280;
    }
    :global(.code-token-section) {
        color: #7c3aed;
    }
    :global(.code-token-operator) {
        color: #9ca3af;
    }
    :global(.code-token-command) {
        color: #0f766e;
        font-weight: 600;
    }
    :global(.code-token-flag) {
        color: #c2410c;
    }
    :global(.code-token-comment) {
        color: #64748b;
        font-style: italic;
    }
</style>
