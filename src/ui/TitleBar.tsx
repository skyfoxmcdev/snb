import { isMacOS } from "../platform";
import { IconClose, IconMaximize, IconMinimize } from "./Icons";

interface TitleBarProps {
  title: string;
  labels: { minimize: string; maximize: string; close: string };
  onMinimize: () => void;
  onMaximize: () => void;
  onClose: () => void;
}

export function TitleBar({ title, labels, onMinimize, onMaximize, onClose }: TitleBarProps) {
  return (
    <header className="titlebar" data-tauri-drag-region>
      <span className="titlebar-name" data-tauri-drag-region>
        {title}
      </span>
      {!isMacOS && (
        <div className="titlebar-actions">
          <button type="button" className="window-button" aria-label={labels.minimize} onClick={onMinimize}>
            <IconMinimize size={15} />
          </button>
          <button type="button" className="window-button" aria-label={labels.maximize} onClick={onMaximize}>
            <IconMaximize size={13} />
          </button>
          <button type="button" className="window-button window-button--close" aria-label={labels.close} onClick={onClose}>
            <IconClose size={15} />
          </button>
        </div>
      )}
    </header>
  );
}
