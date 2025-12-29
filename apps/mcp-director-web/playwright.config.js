import { defineConfig, devices } from '@playwright/test';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const serverScript = path.join(__dirname, 'scripts', 'e2e-servers.js');

export default defineConfig({
	testDir: './tests/e2e',
	timeout: 60 * 1000,
	expect: {
		timeout: 10 * 1000
	},
	fullyParallel: false,
	retries: process.env.CI ? 1 : 0,
	workers: process.env.CI ? 1 : undefined,
	use: {
		baseURL: 'http://127.0.0.1:5173',
		trace: 'on-first-retry'
	},
	webServer: {
		command: `node "${serverScript}"`,
		url: 'http://127.0.0.1:5173',
		reuseExistingServer: false,
		timeout: 120 * 1000
	},
	projects: [
		{
			name: 'chromium',
			use: { ...devices['Desktop Chrome'] }
		}
	]
});
