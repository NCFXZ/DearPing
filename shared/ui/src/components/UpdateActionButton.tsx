import React, { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { UpdateState, UpdateStatusInfo } from "../types";
import { IconCheck } from "./Icons";

interface UpdateActionButtonProps {
  status: UpdateStatusInfo;
  onCheck: () => void;
  onDownload: () => void;
  onInstall: () => void;
}

const RING_RADIUS = 5.5;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;
const EXIT_DURATION_MS = 180;

export const UpdateActionButton: React.FC<UpdateActionButtonProps> = ({
  status,
  onCheck,
  onDownload,
  onInstall,
}) => {
  const { t } = useI18n();
  const prevStateRef = useRef<UpdateState>(status.state);
  const [exitingState, setExitingState] = useState<UpdateState | null>(null);
  const [transitionGen, setTransitionGen] = useState(0);

  useEffect(() => {
    if (status.state !== prevStateRef.current) {
      setExitingState(prevStateRef.current);
      prevStateRef.current = status.state;
      setTransitionGen((g) => g + 1);
      const timer = window.setTimeout(() => {
        setExitingState(null);
      }, EXIT_DURATION_MS);
      return () => window.clearTimeout(timer);
    }
    return undefined;
  }, [status.state]);

  const pct =
    status.total_bytes && status.total_bytes > 0
      ? Math.min(
          100,
          Math.max(0, Math.round((status.downloaded_bytes / status.total_bytes) * 100))
        )
      : 0;

  const handleClick = () => {
    switch (status.state) {
      case "checking":
      case "downloading":
        return;
      case "available":
        onDownload();
        return;
      case "ready_to_install":
        onInstall();
        return;
      case "idle":
      case "up_to_date":
      case "error":
      default:
        onCheck();
    }
  };

  const tooltip = (() => {
    switch (status.state) {
      case "checking":
        return t.checkingUpdates;
      case "up_to_date":
        return t.upToDateLabel;
      case "available":
        return status.latest_version
          ? t.updateAvailableLabel(status.latest_version)
          : t.downloadUpdateBtn;
      case "downloading":
        return t.downloadingProgress(pct);
      case "ready_to_install":
        return status.latest_version
          ? t.readyToInstallLabel(status.latest_version)
          : t.updateNowBtn;
      case "error":
        return status.error || t.updateFailedLabel;
      case "idle":
      default:
        return t.checkUpdatesBtn;
    }
  })();

  const isBusy = status.state === "checking" || status.state === "downloading";

  const renderStateContent = (stateKind: UpdateState) => {
    switch (stateKind) {
      case "checking":
        return (
          <svg
            className="dp-update-spinner"
            width="14"
            height="14"
            viewBox="0 0 16 16"
            aria-hidden="true"
          >
            <circle
              cx="8"
              cy="8"
              r={RING_RADIUS}
              fill="none"
              stroke="currentColor"
              strokeWidth="1.9"
              strokeOpacity="0.28"
            />
            <circle
              cx="8"
              cy="8"
              r={RING_RADIUS}
              fill="none"
              stroke="currentColor"
              strokeWidth="1.9"
              strokeLinecap="round"
              strokeDasharray={`${RING_CIRCUMFERENCE * 0.34} ${RING_CIRCUMFERENCE}`}
            />
          </svg>
        );

      case "up_to_date":
        return <IconCheck size={14} />;

      case "downloading": {
        const dashOffset = RING_CIRCUMFERENCE * (1 - pct / 100);
        return (
          <>
            <svg
              className="dp-update-ring"
              width="14"
              height="14"
              viewBox="0 0 16 16"
              aria-hidden="true"
            >
              <circle
                cx="8"
                cy="8"
                r={RING_RADIUS}
                fill="none"
                stroke="currentColor"
                strokeWidth="1.9"
                strokeOpacity="0.28"
              />
              <circle
                cx="8"
                cy="8"
                r={RING_RADIUS}
                fill="none"
                stroke="currentColor"
                strokeWidth="1.9"
                strokeLinecap="round"
                strokeDasharray={RING_CIRCUMFERENCE}
                strokeDashoffset={dashOffset}
                transform="rotate(-90 8 8)"
                style={{
                  transition: "stroke-dashoffset 180ms cubic-bezier(0.22, 1, 0.36, 1)",
                }}
              />
            </svg>
            <span className="dp-update-pct">{pct}%</span>
          </>
        );
      }

      case "available":
        return <span>{t.updateDownloadShort(status.latest_version)}</span>;

      case "ready_to_install":
        return <span>{t.updateNowBtn}</span>;

      case "error":
        return <span>{t.updateFailedLabel}</span>;

      case "idle":
      default:
        return <span>{t.checkUpdatesBtn}</span>;
    }
  };

  return (
    <button
      type="button"
      className={`dp-update-morph-btn state-${status.state}`}
      title={tooltip}
      aria-label={tooltip}
      disabled={isBusy}
      onClick={handleClick}
    >
      {exitingState && (
        <span
          key={`exit-${transitionGen}-${exitingState}`}
          className="dp-update-layer is-exiting"
          aria-hidden="true"
        >
          {renderStateContent(exitingState)}
        </span>
      )}
      <span
        key={`enter-${transitionGen}-${status.state}`}
        className={`dp-update-layer ${
          transitionGen > 0 ? "is-entering" : ""
        } ${status.state === "up_to_date" ? "is-check" : ""}`}
      >
        {renderStateContent(status.state)}
      </span>
    </button>
  );
};
