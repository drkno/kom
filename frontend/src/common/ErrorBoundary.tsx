import React from 'react';

interface State {
    failed: boolean;
    resetKey: string;
}

/**
 * Keeps a failing tab from blanking the whole page. A change of `resetKey`
 * clears the error, e.g. when the user navigates to another tab.
 */
class ErrorBoundary extends React.Component<React.PropsWithChildren<{ resetKey: string }>, State> {
    state: State = { failed: false, resetKey: this.props.resetKey };

    static getDerivedStateFromError(): Partial<State> {
        return { failed: true };
    }

    static getDerivedStateFromProps(props: { resetKey: string }, state: State): Partial<State> | null {
        return props.resetKey === state.resetKey ? null : { failed: false, resetKey: props.resetKey };
    }

    componentDidCatch(error: unknown) {
        console.error('Error rendering page:', error);
    }

    render() {
        return this.state.failed
            ? <p className="alert" role="alert">Something went wrong showing this page. Reload to try again.</p>
            : this.props.children;
    }
}

export default ErrorBoundary;
