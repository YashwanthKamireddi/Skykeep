/**
 * The foot of an app's own sidebar, in an app's own window (Library's `SOLO`): empty until
 * there is something to say there (an app connected through Skykeep at work, the app's sync gone
 * wrong); no account card, which no Apple app shows in its sidebar. In Skykeep's own window it
 * draws nothing.
 */
import { createContext, useContext, type ReactNode } from "react";

export const AppFootContext = createContext<ReactNode>(null);

export function AppFoot() {
  const foot = useContext(AppFootContext);
  return foot ? <div className="app-foot">{foot}</div> : null;
}
