import type { ButtonHTMLAttributes, ReactNode } from 'react';

export function Card({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="twb-card">
      {title ? <h2 className="twb-card-title">{title}</h2> : null}
      {children}
    </section>
  );
}

export function Button({
  variant = 'secondary',
  className = '',
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: 'primary' | 'secondary' | 'danger' }) {
  return <button {...props} className={`twb-btn twb-btn-${variant} ${className}`.trim()} />;
}

export function Badge({ tone = 'neutral', children }: { tone?: 'ok' | 'warn' | 'err' | 'neutral'; children: ReactNode }) {
  return <span className={`twb-badge twb-badge-${tone}`}>{children}</span>;
}

export function EmptyState({ text }: { text: string }) {
  return <p className="twb-muted">{text}</p>;
}
