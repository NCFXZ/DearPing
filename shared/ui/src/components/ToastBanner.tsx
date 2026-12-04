import React from "react";
import { useI18n } from "../i18n";
import type { BannerToast } from "../types";
import { usePresence } from "../utils/motion";
import { Collapse } from "./Collapse";
import { IconCheckCircle, IconClose } from "./Icons";

interface ToastBannerProps {
  toast: BannerToast | null;
  onDismiss: () => void;
  onAction?: (toast: BannerToast) => void;
}

/** 保存成功 / 错误提示条：折叠展开 + 弹性浮现，关闭时折叠收起。 */
export const ToastBanner: React.FC<ToastBannerProps> = ({
  toast,
  onDismiss,
  onAction,
}) => {
  const { t } = useI18n();
  const banner = usePresence(toast);
  if (!banner.item) return null;
  const item = banner.item;
  const isError = item.variant === "error";

  return (
    <Collapse closing={banner.closing}>
      <div
        className={`dp-confirm-banner dp-toast-banner${isError ? " is-error" : ""}`}
        role={isError ? "alert" : "status"}
        aria-live={isError ? "assertive" : "polite"}
      >
        {!isError && (
          <span className="dp-confirm-icon" aria-hidden="true">
            <IconCheckCircle size={20} />
          </span>
        )}
        <div className="dp-confirm-text">
          <div className="dp-confirm-title">{item.title}</div>
          {(item.subtitle || (item.actionLabel && onAction)) && (
            <div className="dp-confirm-sub">
              {item.subtitle && <span>{item.subtitle}</span>}
              {item.actionLabel && onAction && (
                <button
                  type="button"
                  className="dp-link-btn dp-confirm-action"
                  onClick={() => onAction(item)}
                >
                  {item.actionLabel}
                </button>
              )}
            </div>
          )}
        </div>
        <button
          type="button"
          className="dp-banner-close"
          onClick={onDismiss}
          aria-label={t.closeNoticeAria}
        >
          <IconClose size={14} />
        </button>
      </div>
    </Collapse>
  );
};
