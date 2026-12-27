import { Button } from '../components/ui';
import { t, type Locale } from '../i18n/i18n';

export function IdlePromptDialog({
  open,
  locale,
  onKeep,
  onStop,
}: {
  open: boolean;
  locale: Locale;
  onKeep: () => void;
  onStop: () => void;
}) {
  if (!open) return null;
  return (
    <div className="twb-modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="twb-idle-title">
      <div className="twb-modal">
        <h2 id="twb-idle-title">{t(locale, 'idleTitle')}</h2>
        <p className="twb-muted">{t(locale, 'idleMessage')}</p>
        <div className="twb-row">
          <Button variant="primary" onClick={onKeep}>
            {t(locale, 'idleKeep')}
          </Button>
          <Button variant="danger" onClick={onStop}>
            {t(locale, 'idleStop')}
          </Button>
        </div>
      </div>
    </div>
  );
}
