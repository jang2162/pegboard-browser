import type {ConnectInfo} from './connect.tsx';
import type {Moment} from './replay.tsx';

// What app.js gives the pilot (its `kit`): the words, the escaping and the requests have one
// copy, in app.js, whichever of the two draws the view.

/** A waiting confirmation (`pending` or `remotePending` of `overview`). Anything in it may be
 * chosen by an agent or a remote machine: it is shown through `plain` or `nameText` only. */
export type Confirmation = {
  confirmId: string;
  sessionId: string;
  sessionName: string;
  profile: string;
  class: string;
  details?: {label: string; value: string}[];
  offerAllowForSession?: boolean;
  expiresAt: string;
  remote?: {relay: string; relayName: string} | null;
  /** app.js says whether its session has a window on this machine. */
  inWindow?: boolean;
};

export type Policy = {
  deny?: string[];
  neverSkipConfirm?: string[];
  forbidRecordExtras?: string[];
  [flag: string]: unknown;
};

export type Recording = {
  maxAgeDays?: number | null;
  maxTotalGb?: number;
  maxPerRecordingGb?: number;
  screenOffDomains?: string[];
  forbidRecordExtras?: string[];
};

export type RelayLimits = {profiles?: string[] | null; deny?: string[]; maxSessions?: number | null};

export type SyncSettings = {
  settings?: {policy?: Policy; recording?: Recording; relays?: Record<string, RelayLimits>};
  version?: number | null;
  behind?: {version: unknown; since: string} | null;
};

export type SettingsData = {
  s: {
    recording?: Recording;
    version: string;
    fileMatches?: boolean;
    classDefaults?: Record<string, string>;
    status?: {version?: string; chromeVersion?: string; sessions?: number};
  };
  o: {storage?: {totalBytes?: number; keptBytes?: number}; connect?: ConnectInfo};
  lp: {policy?: Policy; version: string} | null;
  remote: {noAccount: boolean; browsers?: {browser: string; name: string}[]};
  sync: {got: SyncSettings} | {error: unknown} | null;
  /** Names what each part shows: a part whose name is the same as before may keep an edit. */
  shown: Record<'device' | 'local' | 'all', number>;
};

/** An open session: `overview`'s, or a remote machine's (every text of that one is its word). */
export type Session = {
  id: string;
  name: string;
  profile: string;
  targets?: unknown;
  lastActivityAt: string;
  recordingId?: string;
  policy?: unknown;
  allowedForSession?: string[];
  /** Its last command as the recording keeps it, and the page it was on. None before the first, from
   * a daemon that does not say it, and of a remote machine's session. */
  last?: unknown;
};

/** A relay as `remote.browsers` says it. */
export type Relay = {
  browser: string;
  name: string;
  online?: boolean;
  version?: string;
  levels?: string[];
};
export type RemoteGroup = {b: Relay; got: {sessions?: Session[]; error?: unknown}};

/** One remote session's view: no `b` when the relay is not in the account. */
export type RemoteShown = {b?: Relay; sessionId: string; session?: Session; error?: unknown};

/** An entry of `confirmations.history`. */
export type Decision = {
  ts: string;
  recordingId: string;
  sessionId: string;
  sessionName: string;
  /** The number of the command's action in the recording. */
  seq?: number;
  command: string;
  outcome: string;
  by?: string | null;
};
export type History = {decisions?: Decision[]; error?: string};

/** An entry of `recordings.list`. */
export type RecordingLine = {
  recordingId: string;
  sessionId: string;
  sessionName: string;
  startedAt: string;
  endedAt?: string | null;
  commands: number;
  failed: number;
  denied: number;
  human: number;
  screen: string;
  totalBytes: number;
  keep?: boolean;
  running?: boolean;
};

/** A member of the account's log (`account.members`). */
export type Member = {
  id: string;
  name: string;
  kind: string;
  os?: string;
  alive: boolean;
  addedBy?: string;
  addedSeq?: number;
};
/** The devices view as devices.js read it. */
export type Account = {
  me: string;
  members: Member[];
  grants: {relay: string; device: string; levels?: string[]}[];
  presence?: {relay: string; online?: boolean; lastSeen?: string; version?: string}[] | null;
  manages: string[];
  relays: Member[];
  devices: Member[];
};

export type Kit = {
  plain(text: unknown, max?: number): string;
  nameText(text: unknown, max?: number): string;
  clock(ts: unknown): string;
  bytes(n: unknown): string;
  word(words: Record<string, string>, key: unknown, max: number): string;
  classWord(c: string): string;
  request(method: string, params?: unknown): Promise<unknown>;
  say(text: string, isError?: boolean): void;
  /** The focus in `part`, whose button was pressed and goes away or is locked, goes to the view's
   * heading. The page is not scrolled. */
  leavePart(part: HTMLElement | null): void;
  errorText(e: unknown): string;
  errorWithMessage(e: unknown): string;
  saveError(e: unknown, what: string, splits?: boolean): void;
  secondsLeft(expiresAt: string): number | null;
  detailText(d: {label: string; value: string}): string;
  confirmSentence(c: Confirmation): string;
  takesPress(click: MouseEvent, readyAt: number): boolean;
  render(): Promise<void>;
  /** Reads the view again for a button in it that goes away with it. */
  again(): Promise<void>;
  /** Reads the view again later, when the error may pass. */
  retryLater(e: unknown): void;
  /** `at`: the moment a recording opens at (replay.tsx Moment). */
  go(view: string, recordingId?: string | null, browser?: string, sessionId?: string, at?: Moment): void;
  /** Goes to where the settings say how an agent is connected. */
  goToConnect(): void;
  policyLine(s: Session): string;
  presenceLine(b: Relay): string;
  send(message: string, ...args: unknown[]): Promise<unknown>;
  RELAY_ID: RegExp;
  SESSION_ID: RegExp;
  RECORDING_ID: RegExp;
  OUTCOME_WORD: Record<string, string>;
  BY_WORD: Record<string, string>;
  SCREEN_WORD: Record<string, string>;
  CLASS_WORD: Record<string, string>;
  VERDICT_WORD: Record<string, string>;
  ALL_CLASSES: string[];
  CONFIRM_CLASSES: string[];
  /** The version a part's save names: the last read's, or the last save's. */
  settingsVersion(part: 'device' | 'local' | 'all'): string | number | null;
  /** What a save of config.toml (`sent`: the version it named) or of the synced settings answered. */
  savedFile(part: 'device' | 'local', sent: string | number | null, result: unknown): void;
  savedAll(result: unknown): void;
  settingsPart(part: 'local' | 'all', value: unknown): void;
  /** Draws the settings again after a save, unless the person went to another view. */
  settingsAgain(): Promise<void>;
  /** Asks for a change of the account, which the browser's own dialog confirms. */
  change(method: string, params: unknown, done: () => void): void;
  auditLine(event: unknown): string;
  ARMED_MS: number;
  MEMBER_ID: RegExp;
  /** The levels the devices view gives. */
  GIVABLE: string[];
  LEVEL_WORD: Record<string, string>;
  LEVEL_DANGER: Record<string, string>;
  EXTRAS: string[];
  EXTRA_WORD: Record<string, string>;
  POLICY_FLAGS: [string, string][];
};
