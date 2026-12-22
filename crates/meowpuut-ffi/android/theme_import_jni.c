/* Compile beside the app's meowpuut_jni.c with MEOWPUUT_SCRIPT. */
#include <jni.h>
#include <stdint.h>
#include <string.h>
#include "meowpuut.h"

#ifdef MEOWPUUT_SCRIPT
/* ThemeNative.importThemeJson(source: ByteArray, params: ByteArray?): ByteArray? */
JNIEXPORT jbyteArray JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ThemeNative_importThemeJson(
    JNIEnv *env, jclass cls, jbyteArray source, jbyteArray params) {
    (void)cls;
    if (!source) return NULL;
    const jsize source_len = (*env)->GetArrayLength(env, source);
    const jsize params_len = params ? (*env)->GetArrayLength(env, params) : 0;
    jbyte *src = source_len ? (*env)->GetByteArrayElements(env, source, NULL) : NULL;
    if (source_len && !src) return NULL;
    jbyte *overrides = params_len ? (*env)->GetByteArrayElements(env, params, NULL) : NULL;
    char *json = NULL;
    if (!params_len || overrides) {
        json = mpl_import_theme((const uint8_t *)src, (size_t)source_len,
                                (const uint8_t *)overrides, (size_t)params_len);
    }
    if (src) (*env)->ReleaseByteArrayElements(env, source, src, JNI_ABORT);
    if (overrides) (*env)->ReleaseByteArrayElements(env, params, overrides, JNI_ABORT);
    if (!json) return NULL;

    /* Preserve ordinary UTF-8, including supplementary Unicode characters. */
    const size_t len = strlen(json);
    jbyteArray out = len <= INT32_MAX ? (*env)->NewByteArray(env, (jsize)len) : NULL;
    if (out) (*env)->SetByteArrayRegion(env, out, 0, (jsize)len, (const jbyte *)json);
    mpl_free_json(json);
    return out;
}

/* ThemeNative.rebindMeow8(themeJson: ByteArray, baseSource: ByteArray): ByteArray? */
JNIEXPORT jbyteArray JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ThemeNative_rebindMeow8(
    JNIEnv *env, jclass cls, jbyteArray theme_json, jbyteArray base_source) {
    (void)cls;
    if (!theme_json) return NULL;
    const jsize json_len = (*env)->GetArrayLength(env, theme_json);
    const jsize base_len = base_source ? (*env)->GetArrayLength(env, base_source) : 0;
    if (!json_len) return NULL;
    jbyte *json_bytes = (*env)->GetByteArrayElements(env, theme_json, NULL);
    if (!json_bytes) return NULL;
    jbyte *base_bytes = base_len ? (*env)->GetByteArrayElements(env, base_source, NULL) : NULL;
    char *rebound = NULL;
    if (!base_len || base_bytes) {
        rebound = mpl_rebind_theme_meow8((const uint8_t *)json_bytes, (size_t)json_len,
                                         (const uint8_t *)base_bytes, (size_t)base_len);
    }
    if (base_bytes) (*env)->ReleaseByteArrayElements(env, base_source, base_bytes, JNI_ABORT);
    (*env)->ReleaseByteArrayElements(env, theme_json, json_bytes, JNI_ABORT);
    if (!rebound) return NULL;

    const size_t len = strlen(rebound);
    jbyteArray out = len <= INT32_MAX ? (*env)->NewByteArray(env, (jsize)len) : NULL;
    if (out) (*env)->SetByteArrayRegion(env, out, 0, (jsize)len, (const jbyte *)rebound);
    mpl_free_json(rebound);
    return out;
}

/* ThemeNative.rebindMeow8Media(themeJson: ByteArray, baseSource: ByteArray, media: ByteArray): ByteArray?
 * The JSON document of mpl_rebind_theme_meow8_media; null on a JNI or internal failure. */
JNIEXPORT jbyteArray JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ThemeNative_rebindMeow8Media(
    JNIEnv *env, jclass cls, jbyteArray theme_json, jbyteArray base_source, jbyteArray media) {
    (void)cls;
    if (!theme_json || !media) return NULL;
    const jsize json_len = (*env)->GetArrayLength(env, theme_json);
    const jsize base_len = base_source ? (*env)->GetArrayLength(env, base_source) : 0;
    const jsize media_len = (*env)->GetArrayLength(env, media);
    if (!json_len || !media_len) return NULL;
    jbyte *json_bytes = (*env)->GetByteArrayElements(env, theme_json, NULL);
    if (!json_bytes) return NULL;
    jbyte *media_bytes = (*env)->GetByteArrayElements(env, media, NULL);
    jbyte *base_bytes = base_len ? (*env)->GetByteArrayElements(env, base_source, NULL) : NULL;
    char *doc = NULL;
    if (media_bytes && (!base_len || base_bytes)) {
        doc = mpl_rebind_theme_meow8_media((const uint8_t *)json_bytes, (size_t)json_len,
                                           (const uint8_t *)base_bytes, (size_t)base_len,
                                           (const uint8_t *)media_bytes, (size_t)media_len);
    }
    if (base_bytes) (*env)->ReleaseByteArrayElements(env, base_source, base_bytes, JNI_ABORT);
    if (media_bytes) (*env)->ReleaseByteArrayElements(env, media, media_bytes, JNI_ABORT);
    (*env)->ReleaseByteArrayElements(env, theme_json, json_bytes, JNI_ABORT);
    if (!doc) return NULL;

    const size_t len = strlen(doc);
    jbyteArray out = len <= INT32_MAX ? (*env)->NewByteArray(env, (jsize)len) : NULL;
    if (out) (*env)->SetByteArrayRegion(env, out, 0, (jsize)len, (const jbyte *)doc);
    mpl_free_json(doc);
    return out;
}
#endif
