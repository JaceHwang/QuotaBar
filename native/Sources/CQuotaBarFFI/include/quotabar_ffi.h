#ifndef QUOTABAR_FFI_H
#define QUOTABAR_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct QuotaBarInstanceLock QuotaBarInstanceLock;
typedef struct QuotaBarDownloadCache QuotaBarDownloadCache;
typedef struct QuotaBarProtocol QuotaBarProtocol;
typedef struct QuotaBarRuntimeClient QuotaBarRuntimeClient;
typedef struct QuotaBarWarningEngine QuotaBarWarningEngine;
typedef struct QuotaBarExperienceEngine QuotaBarExperienceEngine;
typedef struct QuotaBarPresentationState QuotaBarPresentationState;
typedef struct QuotaBarMessageCenterStore QuotaBarMessageCenterStore;
typedef struct QuotaBarBarkDeliveryStore QuotaBarBarkDeliveryStore;

typedef void (*QuotaBarEventCallback)(const char *event_json, void *user_data);

typedef struct QuotaBarDownloadCancel QuotaBarDownloadCancel;
typedef void (*QuotaBarDownloadProgress)(uint64_t received, void *user_data);

/* Keep the handle and callback context live until the download and cancellation calls finish. */
QuotaBarDownloadCancel *quotabar_ffi_download_cancel_new(void);
void quotabar_ffi_download_cancel_trigger(const QuotaBarDownloadCancel *handle);
void quotabar_ffi_download_cancel_free(QuotaBarDownloadCancel *handle);
char *quotabar_ffi_download_asset(const char *req_json, const QuotaBarDownloadCancel *handle,
                                  QuotaBarDownloadProgress progress, void *user_data);

uint32_t quotabar_ffi_abi_version(void);
void quotabar_ffi_string_free(char *ptr);
char *quotabar_ffi_invoke(const char *op, const char *req_json);

QuotaBarInstanceLock *quotabar_ffi_instance_lock_acquire(const char *path, char **error_out);
void quotabar_ffi_instance_lock_free(QuotaBarInstanceLock *handle);

QuotaBarDownloadCache *quotabar_ffi_download_cache_open(const char *root_path, char **error_out);
void quotabar_ffi_download_cache_free(QuotaBarDownloadCache *handle);

QuotaBarProtocol *quotabar_ffi_protocol_new(int32_t tz_offset_secs);
char *quotabar_ffi_protocol_step(QuotaBarProtocol *handle, const char *cmd_json);
void quotabar_ffi_protocol_free(QuotaBarProtocol *handle);

QuotaBarRuntimeClient *quotabar_ffi_runtime_new(
    const char *config_json,
    QuotaBarEventCallback callback,
    void *user_data,
    char **error_out
);
char *quotabar_ffi_runtime_command(QuotaBarRuntimeClient *handle, const char *cmd_json);
void quotabar_ffi_runtime_free(QuotaBarRuntimeClient *handle);

QuotaBarWarningEngine *quotabar_ffi_warning_new(const char *state_json);
char *quotabar_ffi_warning_step(QuotaBarWarningEngine *handle, const char *cmd_json);
void quotabar_ffi_warning_free(QuotaBarWarningEngine *handle);

QuotaBarExperienceEngine *quotabar_ffi_experience_new(const char *config_json);
char *quotabar_ffi_experience_step(QuotaBarExperienceEngine *handle, const char *cmd_json);
void quotabar_ffi_experience_free(QuotaBarExperienceEngine *handle);

QuotaBarPresentationState *quotabar_ffi_presentation_new(void);
char *quotabar_ffi_presentation_step(QuotaBarPresentationState *handle, const char *cmd_json);
void quotabar_ffi_presentation_free(QuotaBarPresentationState *handle);

QuotaBarMessageCenterStore *quotabar_ffi_message_center_open(const char *path);
char *quotabar_ffi_message_center_step(QuotaBarMessageCenterStore *handle, const char *cmd_json);
void quotabar_ffi_message_center_free(QuotaBarMessageCenterStore *handle);

QuotaBarBarkDeliveryStore *quotabar_ffi_bark_delivery_open(const char *path);
char *quotabar_ffi_bark_delivery_step(QuotaBarBarkDeliveryStore *handle, const char *cmd_json);
void quotabar_ffi_bark_delivery_free(QuotaBarBarkDeliveryStore *handle);

#ifdef __cplusplus
}
#endif

#endif /* QUOTABAR_FFI_H */
