import { defineConfig } from 'vitepress'

export default defineConfig({
  title: 'MCP Director',
  description: 'Centralized hub for aggregating MCP servers',
  base: '/mcp-director/',

  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/logo.svg' }]
  ],

  themeConfig: {
    logo: '/logo.svg',

    nav: [
      { text: 'Guide', link: '/guide/installation' },
      { text: 'Configuration', link: '/guide/configuration' },
      { text: 'API', link: '/api/http' },
      { text: 'Architecture', link: '/architecture/overview' }
    ],

    sidebar: {
      '/guide/': [
        {
          text: 'Getting Started',
          items: [
            { text: 'Installation', link: '/guide/installation' },
            { text: 'Quick Start', link: '/guide/quickstart' },
          ]
        },
        {
          text: 'Configuration',
          items: [
            { text: 'Configuration Reference', link: '/guide/configuration' },
            { text: 'CLI Reference', link: '/guide/cli' },
          ]
        },
        {
          text: 'Help',
          items: [
            { text: 'Troubleshooting', link: '/guide/troubleshooting' },
          ]
        }
      ],
      '/api/': [
        {
          text: 'API Reference',
          items: [
            { text: 'HTTP API', link: '/api/http' },
            { text: 'OpenAPI Specification', link: '/api/openapi' },
          ]
        }
      ],
      '/architecture/': [
        {
          text: 'Architecture',
          items: [
            { text: 'Overview', link: '/architecture/overview' },
          ]
        }
      ]
    },

    socialLinks: [
      { icon: 'github', link: 'https://github.com/ursul/mcp-director' }
    ],

    search: {
      provider: 'local'
    },

    footer: {
      message: 'Released under the MIT License.',
      copyright: 'Copyright 2024-present'
    },

    editLink: {
      pattern: 'https://github.com/ursul/mcp-director/edit/master/website/:path',
      text: 'Edit this page on GitHub'
    }
  }
})
