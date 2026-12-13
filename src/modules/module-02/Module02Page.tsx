import { Component, type ReactNode } from "react";
import { Callout, Intent } from "@blueprintjs/core";
import { PluginManager } from "../../component_plugin_manager/PluginManager";
import { translate } from "../../lib/i18n";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
  error: Error | null;
}

class PluginManagerErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  override state: ErrorBoundaryState = {
    hasError: false,
    error: null,
  };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { hasError: true, error };
  }

  override render() {
    if (this.state.hasError) {
      return (
        <div style={{ padding: 24 }}>
          <Callout
            intent={Intent.DANGER}
            title={translate("plugins.crash.title")}
            style={{ overflowWrap: "anywhere" }}
          >
            <p>{translate("plugins.crash.body")}</p>
            <pre style={{ margin: "8px 0", whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
              {this.state.error?.message ?? translate("plugins.crash.unknown")}
            </pre>
          </Callout>
        </div>
      );
    }

    return this.props.children;
  }
}

export function Module02Page() {
  return (
    <PluginManagerErrorBoundary>
      <PluginManager />
    </PluginManagerErrorBoundary>
  );
}
