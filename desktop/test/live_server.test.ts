import { spawn, type ChildProcess } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { DesktopApiClient } from '../src/services/api';

function findTwbBinary(): string | null {
  const candidates = [
    path.resolve(__dirname, '..', '..', 'target', 'debug', process.platform === 'win32' ? 'twb.exe' : 'twb'),
    path.resolve(__dirname, '..', '..', 'target', 'release', process.platform === 'win32' ? 'twb.exe' : 'twb'),
  ];
  return candidates.find((p) => existsSync(p)) ?? null;
}

async function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const srv = createServer();
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      if (!addr || typeof addr === 'string') {
        srv.close();
        reject(new Error('No port'));
        return;
      }
      const port = addr.port;
      srv.close(() => resolve(port));
    });
    srv.on('error', reject);
  });
}

async function waitForHealth(baseUrl: string): Promise<void> {
  for (let i = 0; i < 60; i += 1) {
    try {
      const res = await fetch(`${baseUrl}/api/v1/health`);
      if (res.ok) return;
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error('Server did not become healthy');
}

describe('desktop live twb-server integration', () => {
  it('connects, signs in, syncs projects, and runs timer lifecycle', async () => {
    const bin = findTwbBinary();
    expect(bin).toBeTruthy();

    const dataDir = mkdtempSync(path.join(os.tmpdir(), 'twb-desk-live-'));
    const port = await freePort();
    const baseUrl = `http://127.0.0.1:${port}`;
    const child: ChildProcess = spawn(
      bin!,
      ['--data', dataDir, '--listen', '127.0.0.1', '--port', String(port), '--no-browser'],
      { stdio: 'ignore' },
    );

    try {
      await waitForHealth(baseUrl);
      const code = readFileSync(path.join(dataDir, 'setup.code'), 'utf8').trim();
      const setup = await fetch(`${baseUrl}/api/v1/setup`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', 'x-twb': '1' },
        body: JSON.stringify({
          office_name: 'Desktop Test Office',
          username: 'admin',
          password: 'TestPassword123!',
          currency: 'USD',
          timezone: 'UTC',
          code,
        }),
      });
      expect(setup.status).toBe(201);

      const info = await DesktopApiClient.checkServerInfo(baseUrl);
      expect(info.ok).toBe(true);

      const login = await DesktopApiClient.login(baseUrl, 'admin', 'TestPassword123!');
      expect(login.ok).toBe(true);

      const client = new DesktopApiClient(baseUrl, login.token!);
      const clientRes = await client.request<{ client?: { id: number } }>('POST', '/api/v1/clients', {
        name: 'Desktop Client',
      });
      const clientId = clientRes.client?.id;
      expect(clientId).toBeTruthy();
      const projRes = await client.request<{ project?: { id: number } }>('POST', '/api/v1/projects', {
        name: 'Desktop Project',
        client_id: clientId,
      });
      const projectId = projRes.project?.id;
      expect(projectId).toBeTruthy();

      await client.startTimer({ projectId: projectId!, notes: 'Desktop live test' });
      await client.sendHeartbeat();
      await client.pauseTimer();
      await client.resumeTimer();
      await client.stopTimer();

      const entries = await client.getTimeEntries();
      expect((entries.time_entries ?? entries.items ?? []).length).toBeGreaterThanOrEqual(1);
    } finally {
      child.kill();
      await new Promise((r) => setTimeout(r, 300));
      rmSync(dataDir, { recursive: true, force: true });
    }
  });
});
