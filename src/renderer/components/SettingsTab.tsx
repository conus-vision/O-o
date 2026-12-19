import { Bell, Clock, Play, SlidersHorizontal, Volume2 } from 'lucide-react';
import { getTranslations, languageOf, LANGUAGES, SOUND_OPTIONS } from '@shared/i18n';
import type {
  Language,
  NotificationPreferences,
  SoundId,
  ThemeMode,
} from '@shared/types';
import { playAlertSound } from '@renderer/audio/soundSynth';

interface SettingsTabProps {
  prefs: NotificationPreferences;
  onChange: (next: NotificationPreferences) => void;
}

const REPEAT_PRESETS = [1, 2, 5, 10, 15, 30];
const POLL_PRESETS = [2, 4, 8, 15, 30];

export function SettingsTab({ prefs, onChange }: SettingsTabProps) {
  const lang: Language = languageOf(prefs.language);
  const t = getTranslations(lang);

  const patch = (partial: Partial<NotificationPreferences>) => {
    onChange({ ...prefs, ...partial });
  };

  return (
    <div className="tab-stack">
      <section className="panel">
        <label className="s-row">
          <span>{t.language}</span>
          <select className="select locale-select" value={lang} onChange={(e) => patch({ language: languageOf(e.target.value) })}>
            {Object.entries(LANGUAGES).map(([code, name]) => (
              <option key={code} value={code} lang={code}>{name}</option>
            ))}
          </select>
        </label>
      </section>
      {/* 1. Sound & Alerts */}
      <section className="panel">
        <div className="panel-head">
          <Bell size={12} className="panel-head-icon" />
          <span className="panel-title">{t.alertStyle}</span>
        </div>

        <div className="s-row">
          <span>{t.playSound}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.soundEnabled}
              onChange={(e) => patch({ soundEnabled: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        {prefs.soundEnabled && (
          <div className="s-sub">
            <div className="sound-grid">
              <div className="field-col">
                <span className="field-label">{t.regular}</span>
                <div className="sound-inline">
                  <select
                    className="select"
                    value={prefs.soundId}
                    onChange={(e) => {
                      const id = e.target.value as SoundId;
                      patch({ soundId: id });
                      playAlertSound(id, prefs.volume);
                    }}
                  >
                    {SOUND_OPTIONS.map((opt) => (
                      <option key={opt.id} value={opt.id}>
                        {t[opt.id]}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="icon-btn"
                    title={t.play}
                    onClick={() => playAlertSound(prefs.soundId, prefs.volume)}
                  >
                    <Play size={11} />
                  </button>
                </div>
              </div>

              <div className="field-col">
                <span className="field-label">VIP</span>
                <div className="sound-inline">
                  <select
                    className="select"
                    value={prefs.vipSoundId}
                    onChange={(e) => {
                      const id = e.target.value as SoundId;
                      patch({ vipSoundId: id });
                      playAlertSound(id, prefs.volume);
                    }}
                  >
                    {SOUND_OPTIONS.map((opt) => (
                      <option key={opt.id} value={opt.id}>
                        {t[opt.id]}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="icon-btn"
                    title={t.play + " VIP"}
                    onClick={() => playAlertSound(prefs.vipSoundId, prefs.volume)}
                  >
                    <Play size={11} />
                  </button>
                </div>
              </div>
            </div>

            <div className="vol-row">
              <Volume2 size={13} className="muted-icon" />
              <input
                type="range"
                className="range"
                min={0}
                max={100}
                value={Math.round(prefs.volume * 100)}
                onChange={(e) => patch({ volume: Number(e.target.value) / 100 })}
                onMouseUp={() => playAlertSound(prefs.soundId, prefs.volume)}
              />
              <span className="vol-val">{Math.round(prefs.volume * 100)}%</span>
            </div>
          </div>
        )}

        <div className="s-row">
          <span>{t.popup}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.showDesktopPopup}
              onChange={(e) => patch({ showDesktopPopup: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        {prefs.showDesktopPopup && (
          <div className="s-sub">
            <div className="s-row s-row-sub">
              <span>
                {t.popupNormal}
              </span>
              <label className="switch switch-sm">
                <input
                  type="checkbox"
                  checked={prefs.showPopupForNormal}
                  onChange={(e) => patch({ showPopupForNormal: e.target.checked })}
                />
                <span className="switch-track" />
              </label>
            </div>
            <div className="panel-hint">
              {t.popupHint}
            </div>
          </div>
        )}

        <div className="s-row">
          <span>{t.animateTray}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.blinkTrayIcon}
              onChange={(e) => patch({ blinkTrayIcon: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>
      </section>

      {/* 2. Reminders & Quiet Hours */}
      <section className="panel">
        <div className="panel-head">
          <Clock size={12} className="panel-head-icon" />
          <span className="panel-title">
            {t.reminders}
          </span>
        </div>

        <div className="s-row">
          <span>{t.repeat}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.repeatEnabled}
              onChange={(e) => patch({ repeatEnabled: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        {prefs.repeatEnabled && (
          <div className="s-sub">
            <div className="preset-row">
              {REPEAT_PRESETS.map((mins) => (
                <button
                  key={mins}
                  type="button"
                  className={`f-chip ${prefs.repeatIntervalMinutes === mins ? 'f-chip-active' : ''}`}
                  onClick={() => patch({ repeatIntervalMinutes: mins })}
                >
                  {mins}
                  {t.minuteUnit}
                </button>
              ))}
            </div>

            <div className="s-row s-row-sub">
              <span>{t.vipOnly}</span>
              <label className="switch switch-sm">
                <input
                  type="checkbox"
                  checked={prefs.repeatOnlyVip}
                  onChange={(e) => patch({ repeatOnlyVip: e.target.checked })}
                />
                <span className="switch-track" />
              </label>
            </div>
          </div>
        )}

        <div className="s-sep" />

        <div className="s-row">
          <span>{t.quietHours}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.quietHoursEnabled}
              onChange={(e) => patch({ quietHoursEnabled: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        {prefs.quietHoursEnabled && (
          <div className="s-sub">
            <div className="form-row">
              <input
                type="time"
                className="input"
                value={prefs.quietHoursStart}
                onChange={(e) => patch({ quietHoursStart: e.target.value })}
              />
              <span className="time-dash">—</span>
              <input
                type="time"
                className="input"
                value={prefs.quietHoursEnd}
                onChange={(e) => patch({ quietHoursEnd: e.target.value })}
              />
            </div>

            <div className="s-row s-row-sub">
              <span>{t.allowVip}</span>
              <label className="switch switch-sm">
                <input
                  type="checkbox"
                  checked={prefs.quietHoursAllowVip}
                  onChange={(e) => patch({ quietHoursAllowVip: e.target.checked })}
                />
                <span className="switch-track" />
              </label>
            </div>
          </div>
        )}
      </section>

      {/* 3. System & Privacy */}
      <section className="panel">
        <div className="panel-head">
          <SlidersHorizontal size={12} className="panel-head-icon" />
          <span className="panel-title">
            {t.system}
          </span>
        </div>

        <div className="s-row">
          <span>{t.hideText}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.hideMessagePreview}
              onChange={(e) => patch({ hideMessagePreview: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        <div className="s-row">
          <span>{t.startup}</span>
          <label className="switch switch-sm">
            <input
              type="checkbox"
              checked={prefs.launchAtLogin}
              onChange={(e) => patch({ launchAtLogin: e.target.checked })}
            />
            <span className="switch-track" />
          </label>
        </div>

        <div className="s-row">
          <span>{t.pollInterval}</span>
          <div className="preset-row">
            {POLL_PRESETS.map((secs) => (
              <button
                key={secs}
                type="button"
                className={`f-chip ${prefs.pollIntervalSeconds === secs ? 'f-chip-active' : ''}`}
                onClick={() => patch({ pollIntervalSeconds: secs })}
              >
                {secs}
                {t.secondUnit}
              </button>
            ))}
          </div>
        </div>

        <div className="s-row">
          <span>{t.theme}</span>
          <div className="segmented">
            {(['dark', 'light', 'system'] as ThemeMode[]).map((mode) => (
              <button
                key={mode}
                type="button"
                className={`seg-btn ${prefs.theme === mode ? 'seg-active' : ''}`}
                onClick={() => patch({ theme: mode })}
              >
                {mode === 'dark'
                  ? t.dark
                  : mode === 'light'
                    ? t.light
                    : t.auto}
              </button>
            ))}
          </div>
        </div>
      </section>
    </div>
  );
}
