import { spawn } from 'node:child_process';
import fs from 'node:fs';
import { promises as fsp } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..', '..', '..');
const webRoot = path.join(repoRoot, 'apps', 'mcp-director-web');
const fixturePath = path.join(repoRoot, 'tests', 'fixtures', 'e2e_config.yaml');
const tempConfigPath = path.join(os.tmpdir(), `mcp-director-e2e-${Date.now()}.yaml`);

const configContents = await fsp.readFile(fixturePath, 'utf8');
await fsp.writeFile(tempConfigPath, configContents, 'utf8');

let shuttingDown = false;

const backend = spawn(
	'cargo',
	['run', '-p', 'mcp-director-cli', '--', '--config', tempConfigPath, 'serve', '--no-web'],
	{ cwd: repoRoot, stdio: 'inherit' }
);

const frontend = spawn(
	'npm',
	['run', 'dev', '--', '--port', '5173', '--host', '127.0.0.1'],
	{ cwd: webRoot, stdio: 'inherit' }
);

const stopProcess = (proc, name) => new Promise((resolve) => {
	if (!proc || proc.killed) {
		resolve();
		return;
	}
	const timer = setTimeout(() => {
		try {
			proc.kill('SIGKILL');
		} catch {
			// Ignore kill errors on shutdown.
		}
	}, 5000);
	proc.once('exit', () => {
		clearTimeout(timer);
		resolve();
	});
	try {
		proc.kill('SIGTERM');
	} catch {
		clearTimeout(timer);
		resolve();
	}
});

const cleanup = async () => {
	if (shuttingDown) {
		return;
	}
	shuttingDown = true;
	await Promise.all([
		stopProcess(frontend, 'frontend'),
		stopProcess(backend, 'backend')
	]);
	try {
		await fsp.unlink(tempConfigPath);
	} catch {
		// Ignore cleanup errors.
	}
};

backend.on('exit', (code) => {
	if (!shuttingDown) {
		console.error(`Backend exited unexpectedly with code ${code ?? 'unknown'}.`);
		cleanup().finally(() => process.exit(code ?? 1));
	}
});

frontend.on('exit', (code) => {
	if (!shuttingDown) {
		console.error(`Frontend exited unexpectedly with code ${code ?? 'unknown'}.`);
		cleanup().finally(() => process.exit(code ?? 1));
	}
});

process.on('SIGTERM', () => cleanup().finally(() => process.exit(0)));
process.on('SIGINT', () => cleanup().finally(() => process.exit(0)));
process.on('exit', () => {
	try {
		fs.unlinkSync(tempConfigPath);
	} catch {
		// Ignore cleanup errors.
	}
});
