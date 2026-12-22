/* Share safety JNI (CONTENT_SAFETY.md §5, §7.1). Compile beside the app's
 * meowpuut_jni.c with MEOWPUUT_SKIN (and MEOWPUUT_SCRIPT for verify/hashes).
 * Kotlin: object com.krysta1ll.meowpuut.android.engine.ShareNative. Every
 * Int result is an MPL_SHARE_* code from meowpuut.h. */
#include <jni.h>
#include <stdint.h>
#include <string.h>
#include "meowpuut.h"

#ifdef MEOWPUUT_SKIN
typedef struct {
    jbyteArray array;
    jbyte *bytes;
    size_t len;
    int ok;
} Pinned;

static Pinned pin(JNIEnv *env, jbyteArray array) {
    Pinned p = {array, NULL, 0, 1};
    if (!array) return p;
    p.len = (size_t)(*env)->GetArrayLength(env, array);
    if (p.len) {
        p.bytes = (*env)->GetByteArrayElements(env, array, NULL);
        p.ok = p.bytes != NULL;
    }
    return p;
}

static void unpin(JNIEnv *env, Pinned *p) {
    if (p->bytes) (*env)->ReleaseByteArrayElements(env, p->array, p->bytes, JNI_ABORT);
}

/* The texts hold BMP characters only, so modified UTF-8 equals UTF-8. */
JNIEXPORT jstring JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ShareNative_title(JNIEnv *env, jclass cls, jint status) {
    (void)cls;
    return (*env)->NewStringUTF(env, mpl_share_title(status));
}

JNIEXPORT jstring JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ShareNative_description(JNIEnv *env, jclass cls, jint status) {
    (void)cls;
    return (*env)->NewStringUTF(env, mpl_share_description(status));
}

/* blocklistCheck(bin: ByteArray?, shareId: String?, content: ByteArray?, struct: ByteArray?): Int */
JNIEXPORT jint JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ShareNative_blocklistCheck(
    JNIEnv *env, jclass cls, jbyteArray bin, jstring share_id, jbyteArray content, jbyteArray structure) {
    (void)cls;
    if ((content && (*env)->GetArrayLength(env, content) != 32) ||
        (structure && (*env)->GetArrayLength(env, structure) != 32)) {
        return MPL_SHARE_ARGUMENT;
    }
    Pinned b = pin(env, bin), c = pin(env, content), s = pin(env, structure);
    const char *id = share_id ? (*env)->GetStringUTFChars(env, share_id, NULL) : NULL;
    jint result = MPL_SHARE_ARGUMENT;
    if (b.ok && c.ok && s.ok && (!share_id || id)) {
        result = mpl_blocklist_check((const uint8_t *)b.bytes, b.len, id,
                                     (const uint8_t *)c.bytes, (const uint8_t *)s.bytes);
    }
    if (id) (*env)->ReleaseStringUTFChars(env, share_id, id);
    unpin(env, &b);
    unpin(env, &c);
    unpin(env, &s);
    return result;
}

/* blocklistApply(current: ByteArray?, incoming: ByteArray, keys: ByteArray): Int
 * MPL_SHARE_OK: write incoming atomically as blocklist.bin. */
JNIEXPORT jint JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ShareNative_blocklistApply(
    JNIEnv *env, jclass cls, jbyteArray current, jbyteArray incoming, jbyteArray keys) {
    (void)cls;
    if (!incoming || !keys) return MPL_SHARE_ARGUMENT;
    Pinned cur = pin(env, current), in = pin(env, incoming), k = pin(env, keys);
    jint result = MPL_SHARE_ARGUMENT;
    if (cur.ok && in.ok && k.ok) {
        result = mpl_blocklist_apply((const uint8_t *)cur.bytes, cur.len, (const uint8_t *)in.bytes,
                                     in.len, (const uint8_t *)k.bytes, k.len, NULL);
    }
    unpin(env, &cur);
    unpin(env, &in);
    unpin(env, &k);
    return result;
}
#endif /* MEOWPUUT_SKIN */

#ifdef MEOWPUUT_SCRIPT
static jbyteArray bytes_out(JNIEnv *env, const uint8_t *data, size_t len) {
    jbyteArray out = len <= INT32_MAX ? (*env)->NewByteArray(env, (jsize)len) : NULL;
    if (out) (*env)->SetByteArrayRegion(env, out, 0, (jsize)len, (const jbyte *)data);
    return out;
}

/* verify(code: ByteArray, keys: ByteArray, bin: ByteArray?): ByteArray?
 * Result: [status u8], then, once the signature verified (status 0, 3 or 7):
 * [key_id u8][has_struct u8][share_id 20][issued_at u64 BE][content 32]
 * [struct 32][host_len u8][host], then on status 0 the canonical source
 * (UTF-8) to the end. NULL only when the JVM is out of memory. */
JNIEXPORT jbyteArray JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ShareNative_verify(
    JNIEnv *env, jclass cls, jbyteArray code, jbyteArray keys, jbyteArray bin) {
    (void)cls;
    uint8_t status = MPL_SHARE_ARGUMENT;
    if (!code || !keys) return bytes_out(env, &status, 1);
    Pinned c = pin(env, code), k = pin(env, keys), b = pin(env, bin);
    MplShareInfo info;
    memset(&info, 0, sizeof info);
    char *source = NULL;
    if (c.ok && k.ok && b.ok) {
        status = (uint8_t)mpl_share_verify((const uint8_t *)c.bytes, c.len, (const uint8_t *)k.bytes,
                                           k.len, (const uint8_t *)b.bytes, b.len, &info, &source);
    }
    unpin(env, &c);
    unpin(env, &k);
    unpin(env, &b);
    if (info.share_id[0] == 0) {
        mpl_free_json(source);
        return bytes_out(env, &status, 1);
    }
    const size_t host_len = strlen(info.host);
    const size_t source_len = source ? strlen(source) : 0;
    const size_t head = 1 + 1 + 1 + 20 + 8 + 32 + 32 + 1 + host_len;
    jbyteArray out = head + source_len <= INT32_MAX ? (*env)->NewByteArray(env, (jsize)(head + source_len)) : NULL;
    if (out) {
        uint8_t fixed[1 + 1 + 1 + 20 + 8 + 32 + 32 + 1];
        size_t at = 0;
        fixed[at++] = status;
        fixed[at++] = info.key_id;
        fixed[at++] = info.has_struct_hash;
        memcpy(fixed + at, info.share_id, 20);
        at += 20;
        for (int i = 7; i >= 0; i--) fixed[at++] = (uint8_t)(info.issued_at >> (i * 8));
        memcpy(fixed + at, info.content_hash, 32);
        at += 32;
        memcpy(fixed + at, info.struct_hash, 32);
        at += 32;
        fixed[at++] = (uint8_t)host_len;
        (*env)->SetByteArrayRegion(env, out, 0, (jsize)at, (const jbyte *)fixed);
        (*env)->SetByteArrayRegion(env, out, (jsize)at, (jsize)host_len, (const jbyte *)info.host);
        if (source_len) {
            (*env)->SetByteArrayRegion(env, out, (jsize)head, (jsize)source_len, (const jbyte *)source);
        }
    }
    mpl_free_json(source);
    return out;
}

/* hashes(source: ByteArray): ByteArray? -> [content 32][has_struct u8][struct 32],
 * NULL when the input is no shareable script. */
JNIEXPORT jbyteArray JNICALL
Java_com_krysta1ll_meowpuut_android_engine_ShareNative_hashes(JNIEnv *env, jclass cls, jbyteArray source) {
    (void)cls;
    if (!source) return NULL;
    Pinned s = pin(env, source);
    uint8_t out[65];
    memset(out, 0, sizeof out);
    jint status = s.ok ? mpl_share_hashes((const uint8_t *)s.bytes, s.len, out, out + 33, out + 32)
                       : MPL_SHARE_ARGUMENT;
    unpin(env, &s);
    return status == MPL_SHARE_OK ? bytes_out(env, out, sizeof out) : NULL;
}
#endif /* MEOWPUUT_SCRIPT */
