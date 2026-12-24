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
  o: {storage?: {totalBytes?: number; keptBytes?: number}};
  lp: {policy?: Policy; version: string} | null;
  remote: {noAccount: boolean; browsers?: {browser: string; name: string}[]};
  sync: {got: SyncSettings} | {error: unknown} | null;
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
  errorText(e: unknown): string;
  errorWithMessage(e: unknown): string;
  saveError(e: unknown, what: string, splits?: boolean): void;
  secondsLeft(expiresAt: string): number | null;
  detailText(d: {label: string; value: string}): string;
  confirmSentence(c: Confirmation): string;
  takesPress(click: MouseEvent, readyAt: number): boolean;
  render(): Promise<void>;
  RELAY_ID: RegExp;
  CLASS_WORD: Record<string, string>;
  VERDICT_WORD: Record<string, string>;
  ALL_CLASSES: string[];
  CONFIRM_CLASSES: string[];
  EXTRAS: string[];
  EXTRA_WORD: Record<string, string>;
  POLICY_FLAGS: [string, string][];
};
