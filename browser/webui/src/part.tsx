// A part of a view that keeps an edit in it when the view is read again.
import {Alert, Heading} from '@develma/ui';
import {type ReactNode, type RefObject, createContext, useRef, useState} from 'react';

/** Whether the save of a `Part` is on its way: it stays then. */
export const SavingContext = createContext<RefObject<boolean>>({current: false});

/** Whether what is in a `Part` was changed and not saved yet. */
export const EditedContext = createContext<RefObject<boolean>>({current: false});

/** Told whether the part of the settings of that name has a change that is not saved. */
export const ChangedContext = createContext<(part: string, changed: boolean) => void>(() => {});

// A part of the view. The view was read again: the part starts anew from what was read, unless
// it is being edited and the read brought it nothing new (another part was saved). `read` is what
// it shows, without the version, which its save then takes from the last read.
export function Part({
  read,
  nth,
  children,
  wrap = (x) => x,
}: {
  read: unknown;
  nth: number;
  children: ReactNode;
  /** Puts the line about a lost edit where the part's place needs it (an item of a list). */
  wrap?: (line: ReactNode) => ReactNode;
}) {
  const edited = useRef(false);
  const saving = useRef(false);
  const text = JSON.stringify(read);
  const [shown, setShown] = useState({nth, text, key: 0, lost: false});
  if (shown.nth !== nth) {
    const stays = (edited.current || saving.current) && shown.text === text;
    const lost = edited.current && !stays;
    if (!stays) edited.current = saving.current = false;
    setShown({nth, text, key: stays ? shown.key : shown.key + 1, lost});
  }
  return (
    <>
      {shown.lost &&
        wrap(
        <Alert color="warn" live="polite">
          다른 곳에서 변경해 새 값을 표시합니다. 수정하던 내용은 저장하지 않았습니다.
        </Alert>,
        )}
      <EditedContext key={shown.key} value={edited}>
        <SavingContext value={saving}>{children}</SavingContext>
      </EditedContext>
    </>
  );
}

export function Title({level, children}: {level: 2 | 3; children: ReactNode}) {
  return (
    <Heading level={level} size={level === 2 ? 'sm' : 'title'}>
      {children}
    </Heading>
  );
}
