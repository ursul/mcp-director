const readline = require('readline');

const rl = readline.createInterface({
  input: process.stdin,
  output: process.stdout,
  terminal: false
});

rl.on('line', (line) => {
  try {
    const request = JSON.parse(line);
    if (request.method === 'initialize') {
      console.log(JSON.stringify({
        jsonrpc: '2.0',
        id: request.id,
        result: {
          protocolVersion: '2025-11-25',
          capabilities: {
            tools: {}
          },
          serverInfo: {
            name: 'mock-server',
            version: '0.1.0'
          }
        }
      }));
    } else if (request.method === 'tools/list') {
      console.log(JSON.stringify({
        jsonrpc: '2.0',
        id: request.id,
        result: {
          tools: [
            {
              name: 'hello',
              description: 'Say hello',
              inputSchema: {
                type: 'object',
                properties: {}
              }
            }
          ]
        }
      }));
    } else if (request.method === 'tools/call') {
      if (request.params.name === 'error') {
        console.log(JSON.stringify({
          jsonrpc: '2.0',
          id: request.id,
          error: {
            code: -32000,
            message: 'Intentional error'
          }
        }));
      } else if (request.params.name === 'notify') {
        // Send a notification before the response
        console.log(JSON.stringify({
          jsonrpc: '2.0',
          method: 'notifications/resources/list_changed',
          params: {}
        }));
        
        console.log(JSON.stringify({
          jsonrpc: '2.0',
          id: request.id,
          result: {
            content: [
              {
                type: 'text',
                text: 'Notification sent'
              }
            ]
          }
        }));
      } else {
        console.log(JSON.stringify({
          jsonrpc: '2.0',
          id: request.id,
          result: {
            content: [
              {
                type: 'text',
                text: 'Hello from mock server!'
              }
            ]
          }
        }));
      }
    } else if (request.method === 'resources/list') {
      console.log(JSON.stringify({
        jsonrpc: '2.0',
        id: request.id,
        result: {
          resources: [
            {
              uri: 'test://resource',
              name: 'Test Resource',
              mimeType: 'text/plain'
            }
          ]
        }
      }));
    } else if (request.method === 'prompts/list') {
      console.log(JSON.stringify({
        jsonrpc: '2.0',
        id: request.id,
        result: {
          prompts: [
            {
              name: 'test-prompt',
              description: 'A test prompt'
            }
          ]
        }
      }));
    }
  } catch (e) {
    // Ignore invalid JSON
  }
});
