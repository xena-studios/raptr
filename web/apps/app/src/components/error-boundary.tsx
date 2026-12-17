// A part of the window that breaks on its own (the sidebar, the settings popup) shows its
// error in place, and the rest of the window keeps working.
import { Component, type ReactNode } from "react";
import { report } from "@/lib/errors";

interface Props {
  /** What shows instead, with a way to try again. */
  fallback: (error: unknown, reset: () => void) => ReactNode;
  children: ReactNode;
}

export class ErrorBoundary extends Component<Props, { error: unknown; failed: boolean }> {
  state = { error: null as unknown, failed: false };

  static getDerivedStateFromError(error: unknown) {
    return { error, failed: true };
  }

  componentDidCatch(error: unknown) {
    report(error);
  }

  reset = () => this.setState({ error: null, failed: false });

  render() {
    return this.state.failed
      ? this.props.fallback(this.state.error, this.reset)
      : this.props.children;
  }
}
