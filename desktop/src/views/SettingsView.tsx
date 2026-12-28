import { useState } from 'react';
import { Button, Card } from '../components/ui';
import { t, type Locale } from '../i18n/i18n';
import type { DesktopSnapshot } from '../services/store';

export interface SettingsActions {
  onConnectPassword(
    serverUrl: string,
    username: string,
    password: string,
  ): Promise<{ error?: string | null; requires2fa?: boolean; tempToken?: string }>;
  onVerify2fa(serverUrl: string, tempToken: string, code: string): Promise<string | null>;
  onConnectToken(serverUrl: string, token: string): Promise<string | null>;
  onDisconnect(): Promise<void>;
  onLocaleChange(locale: Locale): void;
  onThemeChange(theme: 'system' | 'light' | 'dark'): void;
  onUpdateShortcuts(toggleTimer: string, showWindow: string): Promise<string | null>;
}

export function SettingsView({
  state,
  locale,
  actions,
}: {
  state: DesktopSnapshot;
  locale: Locale;
  actions: SettingsActions;
}) {
  const [serverUrl, setServerUrl] = useState(state.serverUrl || 'http://127.0.0.1:8088');
  const [username, setUsername] = useState(state.username ?? '');
  const [password, setPassword] = useState('');
  const [totpCode, setTotpCode] = useState('');
  const [pending2fa, setPending2fa] = useState<{ serverUrl: string; tempToken: string } | null>(null);
  const [token, setToken] = useState('');
  const [toggleShortcut, setToggleShortcut] = useState('CommandOrControl+Shift+T');
  const [showShortcut, setShowShortcut] = useState('CommandOrControl+Shift+Period');
  const [feedback, setFeedback] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async (fn: () => Promise<string | null>) => {
    setBusy(true);
    setFeedback(null);
    try {
      const err = await fn();
      setFeedback(err ?? 'Saved.');
    } finally {
      setBusy(false);
    }
  };

  const handlePasswordSignIn = async () => {
    setBusy(true);
    setFeedback(null);
    try {
      const result = await actions.onConnectPassword(serverUrl, username, password);
      if (result.requires2fa && result.tempToken) {
        setPending2fa({ serverUrl, tempToken: result.tempToken });
        setFeedback('Enter your 6-digit two-factor authentication code.');
      } else if (result.error) {
        setFeedback(result.error);
      } else {
        setPassword('');
        setPending2fa(null);
        setFeedback('Connected.');
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="twb-stack">
      <Card title={t(locale, 'connectTitle')}>
        {feedback ? <p className="twb-notice">{feedback}</p> : null}
        <div className="twb-stack">
          <label className="twb-field">
            <span>{t(locale, 'serverUrl')}</span>
            <input type="url" value={serverUrl} onChange={(e) => setServerUrl(e.target.value)} />
          </label>
          {pending2fa ? (
            <>
              <label className="twb-field">
                <span>Authentication code</span>
                <input
                  type="text"
                  inputMode="numeric"
                  value={totpCode}
                  onChange={(e) => setTotpCode(e.target.value)}
                  placeholder="123456"
                />
              </label>
              <div className="twb-row">
                <Button
                  variant="primary"
                  disabled={busy || !totpCode.trim()}
                  onClick={() =>
                    void run(async () => {
                      const err = await actions.onVerify2fa(pending2fa.serverUrl, pending2fa.tempToken, totpCode.trim());
                      if (!err) {
                        setPending2fa(null);
                        setTotpCode('');
                        setPassword('');
                      }
                      return err;
                    })
                  }
                >
                  Verify &amp; connect
                </Button>
                <Button variant="secondary" onClick={() => setPending2fa(null)}>
                  Cancel
                </Button>
              </div>
            </>
          ) : (
            <>
              <label className="twb-field">
                <span>{t(locale, 'username')}</span>
                <input type="text" value={username} onChange={(e) => setUsername(e.target.value)} />
              </label>
              <label className="twb-field">
                <span>{t(locale, 'password')}</span>
                <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} />
              </label>
              <Button variant="primary" disabled={busy} onClick={() => void handlePasswordSignIn()}>
                {t(locale, 'signIn')}
              </Button>
            </>
          )}
          <hr className="twb-sep" />
          <label className="twb-field">
            <span>{t(locale, 'apiToken')}</span>
            <input type="password" value={token} placeholder="tt_..." onChange={(e) => setToken(e.target.value)} />
          </label>
          <div className="twb-row">
            <Button variant="secondary" disabled={busy} onClick={() => void run(() => actions.onConnectToken(serverUrl, token))}>
              Save token
            </Button>
            <Button variant="secondary" onClick={() => void actions.onDisconnect()}>
              {t(locale, 'disconnect')}
            </Button>
          </div>
        </div>
      </Card>

      <Card title="Shortcuts &amp; preferences">
        <div className="twb-stack">
          <div className="twb-row">
            <label className="twb-field">
              <span>Toggle timer shortcut</span>
              <input type="text" value={toggleShortcut} onChange={(e) => setToggleShortcut(e.target.value)} />
            </label>
            <label className="twb-field">
              <span>Show window shortcut</span>
              <input type="text" value={showShortcut} onChange={(e) => setShowShortcut(e.target.value)} />
            </label>
            <Button
              variant="secondary"
              disabled={busy}
              onClick={() => void run(() => actions.onUpdateShortcuts(toggleShortcut, showShortcut))}
            >
              Save shortcuts
            </Button>
          </div>
          <div className="twb-row">
            <label className="twb-field">
              <span>Language</span>
              <select value={state.locale} onChange={(e) => actions.onLocaleChange(e.target.value as Locale)}>
                <option value="en">English</option>
                <option value="de">Deutsch</option>
              </select>
            </label>
            <label className="twb-field">
              <span>Theme</span>
              <select
                value={state.theme}
                onChange={(e) => actions.onThemeChange(e.target.value as 'system' | 'light' | 'dark')}
              >
                <option value="system">System</option>
                <option value="light">Light</option>
                <option value="dark">Dark</option>
              </select>
            </label>
          </div>
        </div>
      </Card>

      <Card title="About">
        <div className="twb-row twb-muted">
          <span>{`Desktop v${state.appVersion}`}</span>
          {state.serverVersion ? <span>{`· Server v${state.serverVersion}`}</span> : null}
        </div>
      </Card>
    </div>
  );
}
