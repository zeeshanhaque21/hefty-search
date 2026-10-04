import type { Suggestion } from '../lib/commands';
import type { FileKind } from '../lib/types';
import { KIND_SINGULAR } from '../lib/query';


interface SuggestionListProps {
  commandSuggestions: readonly Suggestion[];
  kindCompletions: readonly FileKind[];
  activeIndex: number;
  onPick(index: number): void;
}

export function SuggestionList({
  commandSuggestions,
  kindCompletions,
  activeIndex,
  onPick,
}: SuggestionListProps) {
  const hasCommands = commandSuggestions.length > 0;
  const hasKinds = kindCompletions.length > 0;
  if (!hasCommands && !hasKinds) return null;

  const items = [
    ...kindCompletions.map((kind) => ({ key: `kind:${kind}`, label: `type:${kind}`, detail: KIND_SINGULAR[kind] })),
    ...commandSuggestions.map((entry) => ({ key: entry.label, label: entry.label, detail: entry.detail })),
  ];

  return (
    <div className="suggestions" role="listbox" aria-label="Suggestions">
      <div className="suggestions-row">
        {items.map((item, current) => (
          <button
            key={item.key}
            type="button"
            role="option"
            aria-selected={current === activeIndex}
            className={`suggestion${current === activeIndex ? ' is-active' : ''}`}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => onPick(current)}
          >
            {item.label}
            <span className="suggestion-detail">{item.detail}</span>
          </button>
        ))}
      </div>
    </div>
  );
}