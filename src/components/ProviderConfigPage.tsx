import React, { useCallback, useEffect, useState } from 'react';
import { motion, AnimatePresence } from 'framer-motion';
import { ArrowLeft, Cpu, Loader2, Plus, Save, Trash2 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Card } from '@/components/ui/card';
import { ScrollArea } from '@/components/ui/scroll-area';
import { Toast, ToastContainer } from '@/components/ui/toast';
import { cn } from '@/lib/utils';
import { api, type LlmProviderConfigPayload, type LlmProviderRow } from '@/lib/api';
import { emptyLlmProviderConfig } from '@/lib/llmProviderConfig';

interface ProviderConfigPageProps {
  onBack: () => void;
  className?: string;
}

const ENV_HINT: Record<string, string> = {
  baseUrl: 'ANTHROPIC_BASE_URL',
  authToken: 'ANTHROPIC_AUTH_TOKEN',
  model: 'ANTHROPIC_MODEL',
  smallFastModel: 'ANTHROPIC_SMALL_FAST_MODEL',
  defaultHaikuModel: 'ANTHROPIC_DEFAULT_HAIKU_MODEL',
  defaultSonnetModel: 'ANTHROPIC_DEFAULT_SONNET_MODEL',
  defaultOpusModel: 'ANTHROPIC_DEFAULT_OPUS_MODEL',
};

/**
 * LLM Provider 配置：数据存 SQLite `providers` 表，`config_json` 为结构化字段。
 */
export const ProviderConfigPage: React.FC<ProviderConfigPageProps> = ({
  onBack,
  className,
}) => {
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [providers, setProviders] = useState<LlmProviderRow[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [toast, setToast] = useState<{ message: string; type: 'success' | 'error' } | null>(
    null,
  );

  const selected = providers.find((p) => p.id === selectedId) ?? null;

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const rows = await api.listProviders();
      setProviders(rows);
      setSelectedId((prev) => {
        if (prev && rows.some((p) => p.id === prev)) return prev;
        return rows[0]?.id ?? null;
      });
    } catch (e) {
      console.error('[ProviderConfig] load failed', e);
      setToast({ message: 'Failed to load providers', type: 'error' });
      setProviders([]);
      setSelectedId(null);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const updateName = (name: string) => {
    if (!selectedId) return;
    setProviders((prev) =>
      prev.map((p) => (p.id === selectedId ? { ...p, name } : p)),
    );
  };

  const updateConfigField = (field: keyof LlmProviderConfigPayload, value: string) => {
    if (!selectedId) return;
    setProviders((prev) =>
      prev.map((p) =>
        p.id === selectedId
          ? { ...p, config: { ...p.config, [field]: value } }
          : p,
      ),
    );
  };

  const handleSave = async () => {
    if (!selected) {
      setToast({ message: 'Select a provider first', type: 'error' });
      return;
    }
    setSaving(true);
    try {
      const row = await api.upsertProvider({
        id: selected.id,
        name: selected.name.trim() || 'Untitled',
        config: selected.config,
      });
      setProviders((prev) => {
        const i = prev.findIndex((p) => p.id === row.id);
        if (i < 0) return [...prev, row];
        const next = [...prev];
        next[i] = row;
        return next;
      });
      setSelectedId(row.id);
      setToast({ message: 'Provider settings saved', type: 'success' });
    } catch (e) {
      console.error('[ProviderConfig] save failed', e);
      const msg = e instanceof Error ? e.message : String(e);
      setToast({
        message: msg || 'Failed to save provider settings',
        type: 'error',
      });
    } finally {
      setSaving(false);
    }
  };

  const handleAdd = () => {
    const id = crypto.randomUUID();
    const row: LlmProviderRow = {
      id,
      name: `provider-${providers.length + 1}`,
      config: emptyLlmProviderConfig(),
    };
    setProviders((prev) => [...prev, row]);
    setSelectedId(id);
  };

  const handleDelete = async () => {
    if (!selected) return;
    if (!window.confirm('Delete this provider configuration?')) return;
    try {
      await api.deleteProvider(selected.id);
      setProviders((prev) => {
        const next = prev.filter((p) => p.id !== selected.id);
        setSelectedId(next[0]?.id ?? null);
        return next;
      });
      setToast({ message: 'Provider deleted', type: 'success' });
    } catch (e) {
      console.error('[ProviderConfig] delete failed', e);
      setToast({ message: 'Failed to delete provider', type: 'error' });
    }
  };

  const FieldRow = ({
    inputId,
    label,
    envKey,
    field,
    optional,
    value,
    placeholder,
    type = 'text',
  }: {
    inputId: string;
    label: string;
    envKey: keyof typeof ENV_HINT;
    field: keyof LlmProviderConfigPayload;
    optional?: boolean;
    value: string;
    placeholder?: string;
    type?: 'text' | 'password';
  }) => (
    <div className="space-y-2">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <Label htmlFor={inputId}>
          {label}
          {optional ? (
            <span className="text-muted-foreground font-normal"> (optional)</span>
          ) : (
            <span className="text-destructive"> *</span>
          )}
        </Label>
        <span className="text-caption font-mono text-muted-foreground">{ENV_HINT[envKey]}</span>
      </div>
      <Input
        id={inputId}
        type={type}
        value={value}
        placeholder={placeholder}
        onChange={(e) => updateConfigField(field, e.target.value)}
        className="font-mono text-sm"
      />
      {optional && (
        <p className="text-caption text-muted-foreground">
          If empty, uses the value from <span className="font-mono">MODEL</span> (
          {ENV_HINT.model}).
        </p>
      )}
    </div>
  );

  return (
    <div className={cn('flex flex-col h-full bg-white', className)}>
      <div className="w-full max-w-6xl mx-auto flex flex-col flex-1 min-h-0">
        <motion.div
          initial={{ opacity: 0, y: -12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.25 }}
          className="shrink-0"
        >
          <div className="flex items-center justify-between gap-4 flex-wrap p-6">
            <div className="flex items-center gap-3 min-w-0">
              {/* <Button
                variant="ghost"
                size="icon"
                onClick={onBack}
                className="h-8 w-8 shrink-0"
                title="Back"
              >
                <ArrowLeft className="h-4 w-4" />
              </Button> */}
              <div className="min-w-0">
                <h1 className="text-heading-1">Provider</h1>
                <p className="mt-1 text-body-small text-muted-foreground">
                  Presets stored in the <span className="font-mono">providers</span> table (
                  <span className="font-mono">config_json</span>). Maps to Anthropic-compatible env
                  vars. Dev: with <span className="font-mono">TAURI_DEV=1</span>, copy{' '}
                  <span className="font-mono">llm-providers.dev.example.json</span> to{' '}
                  <span className="font-mono">llm-providers.dev.json</span> at repo root
                  (gitignored) to import on startup; override path with{' '}
                  <span className="font-mono">VIBE_DEV_PROVIDERS_JSON</span>.
                </p>
              </div>
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <Button variant="outline" size="default" onClick={handleAdd} className="gap-2">
                <Plus className="h-4 w-4" />
                Add Provider
              </Button>
              <motion.div whileTap={{ scale: 0.97 }} transition={{ duration: 0.15 }}>
                <Button
                  onClick={() => void handleSave()}
                  disabled={saving || loading || !selected}
                  size="default"
                  className="gap-2"
                >
                  {saving ? (
                    <>
                      <Loader2 className="h-4 w-4 animate-spin" />
                      Saving...
                    </>
                  ) : (
                    <>
                      <Save className="h-4 w-4" />
                      Save
                    </>
                  )}
                </Button>
              </motion.div>
            </div>
          </div>
        </motion.div>

        <div className="flex-1 flex flex-col min-h-0 overflow-y-auto p-6">
          <AnimatePresence mode="wait">
            {loading ? (
              <motion.div
                key="loading"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                className="flex flex-1 items-center justify-center py-24"
              >
                <Loader2 className="h-8 w-8 animate-spin text-muted-foreground" />
              </motion.div>
            ) : (
              <motion.div
                key="content"
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.2 }}
                className="flex-1 flex flex-col min-h-0"
              >
                <Card className="flex-1 flex flex-col min-h-[420px] overflow-hidden border-border/80">
                  {providers.length === 0 ? (
                    <div className="flex flex-col items-center justify-center flex-1 py-16 px-6 text-center">
                      <div className="mb-4 p-4 rounded-full bg-primary/10 text-primary">
                        <Cpu className="h-12 w-12" />
                      </div>
                      <h3 className="text-heading-4 mb-2">No providers yet</h3>
                      <p className="text-body-small text-muted-foreground mb-6 max-w-md">
                        Add a preset and fill BASE_URL, AUTH_TOKEN, and MODEL. Optional model fields
                        default to MODEL when left blank.
                      </p>
                      <Button onClick={handleAdd} size="default">
                        <Plus className="h-4 w-4 mr-2" />
                        Add Provider
                      </Button>
                    </div>
                  ) : (
                    <div className="flex flex-1 min-h-0 flex-col sm:flex-row">
                      <div className="w-full sm:w-56 border-b sm:border-b-0 sm:border-r border-border bg-muted/20 flex flex-col shrink-0 max-h-[40vh] sm:max-h-none">
                        <div className="px-3 py-2.5 text-caption font-medium text-muted-foreground border-b border-border/60">
                          Configurations
                        </div>
                        <ScrollArea className="flex-1 min-h-0">
                          <div className="p-2 space-y-1">
                            {providers.map((p) => (
                              <button
                                key={p.id}
                                type="button"
                                onClick={() => setSelectedId(p.id)}
                                className={cn(
                                  'w-full text-left px-3 py-2 rounded-md text-sm truncate transition-colors',
                                  selectedId === p.id
                                    ? 'bg-primary text-primary-foreground shadow-sm'
                                    : 'hover:bg-muted/80 text-foreground',
                                )}
                              >
                                {p.name || 'Untitled'}
                              </button>
                            ))}
                          </div>
                        </ScrollArea>
                      </div>

                      <div className="flex-1 flex flex-col min-w-0 min-h-0 overflow-y-auto">
                        {selected ? (
                          <div className="p-6 space-y-8">
                            <div className="space-y-2 max-w-xl">
                              <Label htmlFor="provider-display-name">
                                Display name<span className="text-destructive"> *</span>
                              </Label>
                              <Input
                                id="provider-display-name"
                                value={selected.name}
                                onChange={(e) => updateName(e.target.value)}
                                placeholder="e.g. kimi, opus"
                              />
                            </div>

                            <div>
                              <h3 className="text-heading-4 mb-4">Required</h3>
                              <div className="space-y-6 max-w-xl">
                                <FieldRow
                                  inputId="f-base-url"
                                  label="BASE_URL"
                                  envKey="baseUrl"
                                  field="baseUrl"
                                  value={selected.config.baseUrl}
                                  placeholder="https://..."
                                />
                                <FieldRow
                                  inputId="f-auth"
                                  label="AUTH_TOKEN"
                                  envKey="authToken"
                                  field="authToken"
                                  value={selected.config.authToken}
                                  placeholder="sk-..."
                                  type="password"
                                />
                                <FieldRow
                                  inputId="f-model"
                                  label="MODEL"
                                  envKey="model"
                                  field="model"
                                  value={selected.config.model}
                                  placeholder="e.g. claude-sonnet-4-20250514"
                                />
                              </div>
                            </div>

                            <div>
                              <h3 className="text-heading-4 mb-1">Optional</h3>
                              <p className="text-body-small text-muted-foreground mb-4">
                                Leave blank to use <span className="font-mono">MODEL</span> (
                                {ENV_HINT.model}).
                              </p>
                              <div className="space-y-6 max-w-xl">
                                <FieldRow
                                  inputId="f-small"
                                  label="SMALL_FAST_MODEL"
                                  envKey="smallFastModel"
                                  field="smallFastModel"
                                  optional
                                  value={selected.config.smallFastModel}
                                  placeholder="Same as MODEL if empty"
                                />
                                <FieldRow
                                  inputId="f-haiku"
                                  label="DEFAULT_HAIKU_MODEL"
                                  envKey="defaultHaikuModel"
                                  field="defaultHaikuModel"
                                  optional
                                  value={selected.config.defaultHaikuModel}
                                  placeholder="Same as MODEL if empty"
                                />
                                <FieldRow
                                  inputId="f-sonnet"
                                  label="DEFAULT_SONNET_MODEL"
                                  envKey="defaultSonnetModel"
                                  field="defaultSonnetModel"
                                  optional
                                  value={selected.config.defaultSonnetModel}
                                  placeholder="Same as MODEL if empty"
                                />
                                <FieldRow
                                  inputId="f-opus"
                                  label="DEFAULT_OPUS_MODEL"
                                  envKey="defaultOpusModel"
                                  field="defaultOpusModel"
                                  optional
                                  value={selected.config.defaultOpusModel}
                                  placeholder="Same as MODEL if empty"
                                />
                              </div>
                            </div>

                            <div className="pt-2 border-t border-border">
                              <Button variant="destructive" size="default" onClick={() => void handleDelete()}>
                                <Trash2 className="h-4 w-4 mr-2" />
                                Delete provider
                              </Button>
                            </div>
                          </div>
                        ) : (
                          <div className="flex-1 flex items-center justify-center text-body-small text-muted-foreground p-6">
                            Select a provider on the left or add a new one
                          </div>
                        )}
                      </div>
                    </div>
                  )}
                </Card>
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      </div>

      <ToastContainer>
        {toast && (
          <Toast message={toast.message} type={toast.type} onDismiss={() => setToast(null)} />
        )}
      </ToastContainer>
    </div>
  );
};
