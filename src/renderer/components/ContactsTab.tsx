import { useEffect, useMemo, useState } from 'react';
import {
  Check,
  Pencil,
  Plus,
  SlidersHorizontal,
  Star,
  Trash2,
  UserCheck,
  VolumeX,
  X,
} from 'lucide-react';
import { getTranslations, languageOf, SOUND_OPTIONS } from '@shared/i18n';
import {
  MESSENGER_META,
  PRIMARY_MESSENGERS,
  type AppStateSnapshot,
  type ContactMatchType,
  type ContactRule,
  type ContactRuleRole,
  type FilterMode,
  type MessengerId,
  type SoundId,
} from '@shared/types';
import { MessengerIcon } from './MessengerIcon';

interface ContactsTabProps {
  snapshot: AppStateSnapshot;
  onChangeFilterMode: (mode: FilterMode) => void;
  onUpsertRule: (rule: ContactRule) => void;
  onDeleteRule: (ruleId: string) => void;
  onDeleteRules: (ruleIds: string[]) => void;
  onMoveRulesRole: (ruleIds: string[], role: ContactRuleRole) => void;
}

const FILTER_MODES = [
  { id: 'all_except_muted', label: 'all' },
  { id: 'only_vip', label: 'vipOnly' },
  { id: 'all_highlight_vip', label: 'quietVip' },
] as const;

const ROLE_GROUPS = [
  { role: 'vip', hint: 'vipHint' },
  { role: 'normal', hint: 'normalHint' },
  { role: 'mute', hint: 'muteHint' },
] as const;

export function ContactsTab({
  snapshot,
  onChangeFilterMode,
  onUpsertRule,
  onDeleteRule,
  onDeleteRules,
  onMoveRulesRole,
}: ContactsTabProps) {
  const lang = languageOf(snapshot.config.preferences.language);
  const t = getTranslations(lang);

  const [editingRule, setEditingRule] = useState<ContactRule | null>(null);
  const [namePattern, setNamePattern] = useState('');
  const [messenger, setMessenger] = useState<string>('any');
  const [role, setRole] = useState<ContactRuleRole>('vip');
  const [matchType, setMatchType] = useState<ContactMatchType>('contains');
  const [customSound, setCustomSound] = useState<SoundId | ''>('');
  const [customRepeat, setCustomRepeat] = useState<string>('');
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());

  // Prune selection if rules were removed externally
  useEffect(() => {
    const valid = new Set(snapshot.config.rules.map((r) => r.id));
    setSelectedIds((prev) => {
      let changed = false;
      const next = new Set<string>();
      for (const id of prev) {
        if (valid.has(id)) {
          next.add(id);
        } else {
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [snapshot.config.rules]);

  const groupedRules = useMemo(() => {
    const map: Record<ContactRuleRole, ContactRule[]> = {
      vip: [],
      normal: [],
      mute: [],
    };
    for (const r of snapshot.config.rules) {
      if (r.role === 'vip' || r.role === 'normal' || r.role === 'mute') {
        map[r.role].push(r);
      } else {
        map.normal.push(r);
      }
    }
    return map;
  }, [snapshot.config.rules]);

  const selectedArray = useMemo(() => Array.from(selectedIds), [selectedIds]);
  const selectedRules = useMemo(
    () => snapshot.config.rules.filter((r) => selectedIds.has(r.id)),
    [snapshot.config.rules, selectedIds]
  );

  const allSelectedInRole = (targetRole: ContactRuleRole) =>
    selectedRules.length > 0 && selectedRules.every((r) => r.role === targetRole);

  const toggleSelectOne = (ruleId: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(ruleId)) {
        next.delete(ruleId);
      } else {
        next.add(ruleId);
      }
      return next;
    });
  };

  const toggleSelectGroup = (rulesInGroup: ContactRule[]) => {
    if (rulesInGroup.length === 0) return;
    const allChecked = rulesInGroup.every((r) => selectedIds.has(r.id));
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (allChecked) {
        for (const r of rulesInGroup) next.delete(r.id);
      } else {
        for (const r of rulesInGroup) next.add(r.id);
      }
      return next;
    });
  };

  const handleBulkMove = (targetRole: ContactRuleRole) => {
    if (selectedArray.length === 0) return;
    onMoveRulesRole(selectedArray, targetRole);
    setSelectedIds(new Set());
  };

  const handleBulkDelete = () => {
    if (selectedArray.length === 0) return;
    if (editingRule && selectedIds.has(editingRule.id)) {
      resetForm();
    }
    onDeleteRules(selectedArray);
    setSelectedIds(new Set());
  };

  const resetForm = () => {
    setEditingRule(null);
    setNamePattern('');
    setMessenger('any');
    setRole('vip');
    setMatchType('contains');
    setCustomSound('');
    setCustomRepeat('');
  };

  const startEditing = (rule: ContactRule) => {
    setEditingRule(rule);
    setNamePattern(rule.namePattern);
    setMessenger(rule.messenger);
    setRole(rule.role);
    setMatchType(rule.matchType);
    setCustomSound(rule.customSound ?? '');
    setCustomRepeat(rule.customRepeatMinutes ? String(rule.customRepeatMinutes) : '');
    if (rule.matchType !== 'contains' || rule.customSound || rule.customRepeatMinutes) {
      setShowAdvanced(true);
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const cleaned = namePattern.trim();
    if (!cleaned) return;

    const repeatNum = Number(customRepeat);
    onUpsertRule({
      id: editingRule?.id ?? '',
      namePattern: cleaned,
      messenger: messenger as MessengerId | 'any',
      role,
      matchType,
      customSound: role === 'vip' && customSound ? (customSound as SoundId) : undefined,
      customRepeatMinutes: role === 'vip' && repeatNum > 0 ? repeatNum : undefined,
      enabled: editingRule ? editingRule.enabled : true,
      createdAt: editingRule?.createdAt ?? Date.now(),
    });
    resetForm();
  };

  const activeMode = snapshot.config.preferences.filterMode;
  const activeModeDesc = t[activeMode];

  const groupLabel = (r: ContactRuleRole) => {
    if (r === 'vip') return t.important;
    if (r === 'normal') return t.normal;
    return t.ignored;
  };

  const renderRoleIcon = (r: ContactRuleRole, size = 12) => {
    if (r === 'vip') return <Star size={size} />;
    if (r === 'normal') return <UserCheck size={size} />;
    return <VolumeX size={size} />;
  };

  return (
    <div className="tab-stack">
      {/* 1. Compact 3-way filter switcher */}
      <section className="panel">
        <div className="panel-head">
          <span className="panel-title">{t.filterMode}</span>
        </div>
        <div className="segmented segmented-full">
          {FILTER_MODES.map((m) => (
            <button
              key={m.id}
              type="button"
              className={`seg-btn ${activeMode === m.id ? 'seg-active' : ''}`}
              onClick={() => onChangeFilterMode(m.id)}
            >
              {t[m.label]}
            </button>
          ))}
        </div>
        <div className="panel-hint">{activeModeDesc}</div>
      </section>

      {/* 2. Compact add / edit rule form */}
      <section className="panel">
        <div className="panel-head">
          <span className="panel-title">
            {editingRule ? t.editRule : t.addRule}
          </span>
        </div>

        <form className="compact-form" onSubmit={handleSubmit}>
          <div className="form-row">
            <input
              type="text"
              className="input"
              value={namePattern}
              onChange={(e) => setNamePattern(e.target.value)}
              placeholder={t.nameHint}
            />
            <div className="segmented">
              <button
                type="button"
                className={`seg-btn seg-icon ${role === 'vip' ? 'seg-active seg-vip' : ''}`}
                title={t.important}
                onClick={() => setRole('vip')}
              >
                <Star size={12} />
              </button>
              <button
                type="button"
                className={`seg-btn seg-icon ${role === 'normal' ? 'seg-active seg-normal' : ''}`}
                title={t.normal}
                onClick={() => setRole('normal')}
              >
                <UserCheck size={12} />
              </button>
              <button
                type="button"
                className={`seg-btn seg-icon ${role === 'mute' ? 'seg-active' : ''}`}
                title={t.ignore}
                onClick={() => setRole('mute')}
              >
                <VolumeX size={12} />
              </button>
            </div>
          </div>

          <div className="form-row">
            <select
              className="select"
              value={messenger}
              onChange={(e) => setMessenger(e.target.value)}
            >
              <option value="any">{t.anyMessenger}</option>
              {PRIMARY_MESSENGERS.map((id) => (
                <option key={id} value={id}>
                  {MESSENGER_META[id].name}
                </option>
              ))}
            </select>

            <button
              type="button"
              className={`icon-btn ${showAdvanced ? 'icon-btn-active' : ''}`}
              title={t.advanced}
              onClick={() => setShowAdvanced((v) => !v)}
            >
              <SlidersHorizontal size={13} />
            </button>

            {editingRule && (
              <button
                type="button"
                className="icon-btn"
                title={t.cancel}
                onClick={resetForm}
              >
                <X size={13} />
              </button>
            )}

            <button
              type="submit"
              className="btn btn-primary btn-sm"
              disabled={!namePattern.trim()}
            >
              {editingRule ? <Check size={13} /> : <Plus size={13} />}
              {editingRule ? t.save : t.add}
            </button>
          </div>

          {snapshot.knownContacts.length > 0 && (
            <div className="recent-strip">
              {snapshot.knownContacts.slice(0, 6).map((c) => (
                <button
                  key={`${c.messenger}-${c.name}`}
                  type="button"
                  className="f-chip"
                  onClick={() => {
                    setNamePattern(c.name);
                    setMessenger(c.messenger);
                  }}
                >
                  <MessengerIcon id={c.messenger} size={11} />
                  <span>{c.name}</span>
                </button>
              ))}
            </div>
          )}

          {showAdvanced && (
            <div className="adv-grid">
              <label className="field-col">
                <span className="field-label">
                  {t.match}
                </span>
                <select
                  className="select"
                  value={matchType}
                  onChange={(e) => setMatchType(e.target.value as ContactMatchType)}
                >
                  <option value="contains">{t.contains}</option>
                  <option value="exact">{t.exact}</option>
                  <option value="regex">{t.regex}</option>
                </select>
              </label>

              {role === 'vip' && (
                <>
                  <label className="field-col">
                    <span className="field-label">
                      {t.sound}
                    </span>
                    <select
                      className="select"
                      value={customSound}
                      onChange={(e) => setCustomSound(e.target.value as SoundId | '')}
                    >
                      <option value="">{t.defaultSound}</option>
                      {SOUND_OPTIONS.map((opt) => (
                        <option key={opt.id} value={opt.id}>
                          {t[opt.id]}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label className="field-col field-col-xs">
                    <span className="field-label">
                      {t.shortMinutes}
                    </span>
                    <input
                      type="number"
                      min={1}
                      max={120}
                      className="input"
                      placeholder="5"
                      value={customRepeat}
                      onChange={(e) => setCustomRepeat(e.target.value)}
                    />
                  </label>
                </>
              )}
            </div>
          )}
        </form>
      </section>

      {/* 3. Grouped Contacts List with Multi-Select, Move & Remove */}
      <section className="panel panel-flush">
        <div className="panel-head panel-head-pad">
          <span className="panel-title">{t.rules}</span>
          <span className="panel-cnt">{snapshot.config.rules.length}</span>
        </div>

        {/* Bulk selection action bar */}
        {selectedIds.size > 0 && (
          <div className="bulk-bar">
            <div className="bulk-bar-left">
              <span className="bulk-count">
                {t.selected}: {selectedIds.size}
              </span>
              <button
                type="button"
                className="icon-btn icon-btn-xs"
                title={t.cancel}
                onClick={() => setSelectedIds(new Set())}
              >
                <X size={12} />
              </button>
            </div>

            <div className="bulk-bar-actions">
              <button
                type="button"
                className="bulk-btn bulk-btn-vip"
                disabled={allSelectedInRole('vip')}
                title={`${t.move}: ${t.important}`}
                onClick={() => handleBulkMove('vip')}
              >
                <Star size={11} />
                <span>{t.important}</span>
              </button>
              <button
                type="button"
                className="bulk-btn bulk-btn-normal"
                disabled={allSelectedInRole('normal')}
                title={`${t.move}: ${t.normal}`}
                onClick={() => handleBulkMove('normal')}
              >
                <UserCheck size={11} />
                <span>{t.normal}</span>
              </button>
              <button
                type="button"
                className="bulk-btn bulk-btn-mute"
                disabled={allSelectedInRole('mute')}
                title={`${t.move}: ${t.ignored}`}
                onClick={() => handleBulkMove('mute')}
              >
                <VolumeX size={11} />
                <span>{t.ignore}</span>
              </button>
              <button
                type="button"
                className="bulk-btn bulk-btn-danger"
                title={t.removeGroup}
                onClick={handleBulkDelete}
              >
                <Trash2 size={11} />
              </button>
            </div>
          </div>
        )}

        <div className="rule-groups">
          {ROLE_GROUPS.map((group) => {
            const items = groupedRules[group.role];
            const selectedInGroup = items.filter((r) => selectedIds.has(r.id)).length;
            const allChecked = items.length > 0 && selectedInGroup === items.length;
            const someChecked = selectedInGroup > 0 && selectedInGroup < items.length;

            return (
              <div key={group.role} className="rule-group">
                <div
                  className="rule-group-head"
                  title={t[group.hint]}
                >
                  <input
                    type="checkbox"
                    className="rule-check"
                    disabled={items.length === 0}
                    checked={allChecked}
                    ref={(el) => {
                      if (el) el.indeterminate = someChecked;
                    }}
                    onChange={() => toggleSelectGroup(items)}
                  />
                  <span className={`role-icon role-icon-${group.role}`}>
                    {renderRoleIcon(group.role, 12)}
                  </span>
                  <span className="rule-group-title">{groupLabel(group.role)}</span>
                  <span className="panel-cnt">{items.length}</span>
                </div>

                {items.length > 0 && (
                  <div className="rules-list">
                    {items.map((rule) => {
                      const soundMeta = rule.customSound
                        ? SOUND_OPTIONS.find((opt) => opt.id === rule.customSound)
                        : null;
                      const isEditing = editingRule?.id === rule.id;
                      const isSelected = selectedIds.has(rule.id);

                      return (
                        <div
                          key={rule.id}
                          className={`rule-row ${!rule.enabled ? 'rule-row-off' : ''} ${
                            isEditing ? 'rule-row-editing' : ''
                          } ${isSelected ? 'rule-row-selected' : ''}`}
                        >
                          <input
                            type="checkbox"
                            className="rule-check"
                            checked={isSelected}
                            onChange={() => toggleSelectOne(rule.id)}
                          />

                          <button
                            type="button"
                            className="rule-info rule-info-btn"
                            onClick={() => toggleSelectOne(rule.id)}
                          >
                            <div className="rule-main">
                              <span className="rule-pattern">{rule.namePattern}</span>
                              {rule.messenger !== 'any' && (
                                <MessengerIcon
                                  id={rule.messenger as MessengerId}
                                  size={12}
                                  className="shrink-0"
                                />
                              )}
                            </div>
                            {(rule.matchType !== 'contains' ||
                              soundMeta ||
                              rule.customRepeatMinutes) && (
                              <div className="rule-sub">
                                {rule.matchType !== 'contains' && (
                                  <span>{rule.matchType}</span>
                                )}
                                {soundMeta && (
                                  <span>
                                    {t[soundMeta.id]}
                                  </span>
                                )}
                                {rule.customRepeatMinutes && (
                                  <span>
                                    {rule.customRepeatMinutes} {t.minutes}
                                  </span>
                                )}
                              </div>
                            )}
                          </button>

                          <div className="row-actions">
                            <label
                              className="switch switch-sm"
                              title={t.toggle}
                            >
                              <input
                                type="checkbox"
                                checked={rule.enabled}
                                onChange={(e) =>
                                  onUpsertRule({ ...rule, enabled: e.target.checked })
                                }
                              />
                              <span className="switch-track" />
                            </label>
                            <button
                              type="button"
                              className="icon-btn icon-btn-xs"
                              title={t.edit}
                              onClick={() => startEditing(rule)}
                            >
                              <Pencil size={12} />
                            </button>
                            <button
                              type="button"
                              className="icon-btn icon-btn-xs icon-btn-danger"
                              title={t.removeGroup}
                              onClick={() => {
                                if (editingRule?.id === rule.id) resetForm();
                                onDeleteRule(rule.id);
                              }}
                            >
                              <Trash2 size={12} />
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
