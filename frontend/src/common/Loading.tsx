import React from 'react';

const Loading: React.FC<{ label?: string }> = ({ label = 'Loading' }) => (
    <div className="loading" role="status" aria-label={label}>
        <span className="loading__dot" />
        <span className="loading__dot" />
        <span className="loading__dot" />
    </div>
);

export default Loading;
