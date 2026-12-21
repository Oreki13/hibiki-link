package dev.gunzho.hibiki

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import okhttp3.OkHttpClient
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Socket
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.Principal
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.X509TrustManager

private const val ALIAS = "hibiki.wifi.v1"

private fun fingerprint(bytes: ByteArray) =
    MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

class DeviceTls : X509ExtendedKeyManager() {
    private val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    init {
        if (!store.containsAlias(ALIAS)) {
            val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore")
            generator.initialize(KeyGenParameterSpec.Builder(ALIAS,
                KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                // Conscrypt passes the pre-hashed TLS transcript to NONEwithECDSA.
                .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_NONE)
                .build())
            generator.generateKeyPair()
        }
    }
    private val cert = store.getCertificate(ALIAS) as X509Certificate
    val id = fingerprint(cert.encoded)
    override fun getPrivateKey(alias: String) = if (alias == ALIAS)
        store.getKey(alias, null) as java.security.PrivateKey else null
    override fun getCertificateChain(alias: String) = if (alias == ALIAS) arrayOf(cert) else null
    override fun getClientAliases(type: String, issuers: Array<out Principal>?) =
        if (type == "EC") arrayOf(ALIAS) else null
    override fun chooseClientAlias(types: Array<out String>, issuers: Array<out Principal>?, socket: Socket?) =
        if ("EC" in types) ALIAS else null
    override fun getServerAliases(type: String?, issuers: Array<out Principal>?) = null
    override fun chooseServerAlias(type: String?, issuers: Array<out Principal>?, socket: Socket?) = null

    private fun sockets(trust: X509TrustManager) =
        SSLContext.getInstance("TLS").apply { init(arrayOf(this@DeviceTls), arrayOf(trust), null) }.socketFactory

    fun client(pin: String): OkHttpClient {
        val trust = DesktopTrust(pin)
        return OkHttpClient.Builder()
            .sslSocketFactory(sockets(trust), trust)
            .proxy(Proxy.NO_PROXY)
            .followRedirects(false)
            .followSslRedirects(false)
            .retryOnConnectionFailure(false)
            .pingInterval(30, TimeUnit.SECONDS)
            .build()
    }

    // USB video: the same key and pin as the control channel, to a port ADB reverse forwards.
    fun socket(pin: String, port: Int): Socket {
        val socket = sockets(DesktopTrust(pin)).createSocket() as SSLSocket
        try {
            socket.tcpNoDelay = true
            socket.soTimeout = 10000 // Only the handshake reads.
            socket.connect(InetSocketAddress(InetAddress.getLoopbackAddress(), port), 10000)
            socket.startHandshake()
            return socket
        } catch (e: Exception) {
            socket.close()
            throw e
        }
    }
}

// QR supplies the trust anchor for this desktop only. OkHttp also checks the IP SAN (127.0.0.1 over USB).
private class DesktopTrust(private val pin: String) : X509TrustManager {
    override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
        throw CertificateException("Server identity required")
    }
    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        val cert = chain.singleOrNull() ?: throw CertificateException("Invalid chain")
        if (fingerprint(cert.publicKey.encoded) != pin) throw CertificateException("Desktop key changed")
        cert.checkValidity()
        try {
            cert.verify(cert.publicKey)
        } catch (e: java.security.GeneralSecurityException) {
            throw CertificateException(e)
        }
    }
}
