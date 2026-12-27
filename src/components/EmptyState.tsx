import { useArriving } from "../lib/sync";
import { Spinner } from "./Spinner";

/**
 * What a pane says when it has nothing to show, said one way in every app, as a Mac's
 * ContentUnavailableView: a symbol, a short title ("No Notes"), a line saying more when there is
 * more to say, and the one thing to do next when there is one, centred in the pane it is in.
 * While something is on its way it turns into a line with a spinner, in the same place, so
 * nothing jumps when it lands.
 */
export function EmptyState({
  icon,
  title,
  busy,
  action,
  className,
  children,
}: {
  icon?: React.ReactNode;
  /** A few words, title case, no full stop: what is missing. */
  title?: React.ReactNode;
  /** On its way: a spinner, announced politely. */
  busy?: boolean;
  action?: { label: string; run: () => void; disabled?: boolean };
  /** A screen's own hook for it (tests), never its look or its place. */
  className?: string;
  /** The line under the title. */
  children?: React.ReactNode;
}) {
  return (
    <div
      className={`empty-state${className ? ` ${className}` : ""}`}
      role={busy ? "status" : undefined}
      aria-live={busy ? "polite" : undefined}
    >
      {busy ? <Spinner /> : icon && <span className="empty-state-icon" aria-hidden="true">{icon}</span>}
      {title && <h2 className="empty-state-title">{title}</h2>}
      {children && <p>{children}</p>}
      {action && (
        <button className="primary" onClick={action.run} disabled={action.disabled}>
          {action.label}
        </button>
      )}
    </div>
  );
}

/**
 * A first sync, said where the content will be: what is coming, and that it is moving. Shown in
 * place of an empty state until the service has landed once, and then never again. `text` says
 * it in the interface's language; an app that gives none says it in English, naming `what`.
 */
export function Arriving({ service, text, className }: { service: string; text: string; className?: string }) {
  if (!useArriving(service)) return null;
  return (
    <EmptyState busy className={`arriving${className ? ` ${className}` : ""}`}>
      {text}
    </EmptyState>
  );
}
