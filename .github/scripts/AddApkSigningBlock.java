import com.android.apksig.internal.apk.ApkSigningBlockUtils;
import com.android.apksig.internal.apk.ApkSigningBlockUtils.SignerConfig;
import com.android.apksig.internal.apk.v2.V2SchemeSigner;
import com.android.apksig.internal.apk.v3.V3SchemeSigner;
import com.android.apksig.internal.util.Pair;
import com.android.apksig.internal.zip.ZipUtils;
import com.android.apksig.util.DataSources;
import com.android.apksig.util.RunnablesExecutor;

import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.cert.Certificate;
import java.security.cert.X509Certificate;
import java.util.ArrayList;
import java.util.List;

/**
 * Adds APK Signature Scheme v2 and v3 to a JAR-signed APK without moving ZIP
 * entries. apksigner rewrites the archive and leaves META-INF/MANIFEST.MF at
 * the end, which makes JarInputStream report that the package has no
 * certificate.
 *
 * <p>The signing block starts on a 4096-byte boundary. Its size is already a
 * multiple of 4096. A block that starts elsewhere is rejected by current
 * package parsers as an APK with no certificates.
 */
public final class AddApkSigningBlock {
    private AddApkSigningBlock() {
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 5) {
            System.err.println("usage: AddApkSigningBlock input output keystore alias minSdk");
            System.exit(2);
        }
        String storePass = System.getenv("ANDROID_KEYSTORE_PASSWORD");
        String keyPass = System.getenv("ANDROID_KEY_PASSWORD");
        if (storePass == null || storePass.isEmpty() || keyPass == null || keyPass.isEmpty()) {
            System.err.println("missing ANDROID_KEYSTORE_PASSWORD or ANDROID_KEY_PASSWORD");
            System.exit(2);
        }
        Path input = Path.of(args[0]);
        Path output = Path.of(args[1]);
        int minSdk = Integer.parseInt(args[4]);
        KeyStore keystore = loadKeyStore(Path.of(args[2]), storePass);
        String alias = args[3];
        PrivateKey privateKey = (PrivateKey) keystore.getKey(alias, keyPass.toCharArray());
        if (privateKey == null) {
            System.err.println("keystore has no private key for the alias");
            System.exit(1);
        }
        Certificate[] chain = keystore.getCertificateChain(alias);
        List<X509Certificate> certificates = new ArrayList<>();
        for (Certificate certificate : chain) {
            certificates.add((X509Certificate) certificate);
        }

        byte[] apk = Files.readAllBytes(input);
        int eocdOffset = findEocd(apk);
        ByteBuffer eocd = ByteBuffer.wrap(apk, eocdOffset, apk.length - eocdOffset);
        eocd.order(ByteOrder.LITTLE_ENDIAN);
        int cdOffset = (int) ZipUtils.getZipEocdCentralDirectoryOffset(eocd);
        int cdSize = (int) ZipUtils.getZipEocdCentralDirectorySizeBytes(eocd);
        if (cdOffset < 0 || cdSize < 0 || cdOffset + cdSize != eocdOffset) {
            System.err.println("APK is not a plain JAR; refusing to insert a signing block");
            System.exit(1);
        }

        // Verifiers digest the EOCD as if its central-directory offset were the
        // start of the signing block, then read the real offset from the file.
        final int page = 4096;
        int padding = (page - (cdOffset % page)) % page;
        byte[] beforeBytes = new byte[cdOffset + padding];
        System.arraycopy(apk, 0, beforeBytes, 0, cdOffset);
        byte[] centralDirectoryBytes = new byte[cdSize];
        System.arraycopy(apk, cdOffset, centralDirectoryBytes, 0, cdSize);
        byte[] eocdBytes = new byte[apk.length - eocdOffset];
        System.arraycopy(apk, eocdOffset, eocdBytes, 0, eocdBytes.length);
        byte[] digestEocdBytes = eocdBytes.clone();
        ByteBuffer digestEocd = ByteBuffer.wrap(digestEocdBytes).order(ByteOrder.LITTLE_ENDIAN);
        digestEocd.position(0);
        ZipUtils.setZipEocdCentralDirectoryOffset(digestEocd, beforeBytes.length);

        SignerConfig signer = new SignerConfig();
        signer.privateKey = privateKey;
        signer.certificates = certificates;
        signer.minSdkVersion = minSdk;
        signer.maxSdkVersion = Integer.MAX_VALUE;
        signer.signatureAlgorithms = V2SchemeSigner.getSuggestedSignatureAlgorithms(
                certificates.get(0).getPublicKey(), minSdk, false, false);
        List<SignerConfig> signers = List.of(signer);

        var v2 = V2SchemeSigner.generateApkSignatureSchemeV2Block(
                RunnablesExecutor.SINGLE_THREADED,
                DataSources.asDataSource(ByteBuffer.wrap(beforeBytes)),
                DataSources.asDataSource(ByteBuffer.wrap(centralDirectoryBytes)),
                DataSources.asDataSource(ByteBuffer.wrap(digestEocdBytes)),
                signers,
                false);
        signer.signatureAlgorithms = V3SchemeSigner.getSuggestedSignatureAlgorithms(
                certificates.get(0).getPublicKey(), minSdk, false, false);
        var v3 = V3SchemeSigner.generateApkSignatureSchemeV3Block(
                RunnablesExecutor.SINGLE_THREADED,
                DataSources.asDataSource(ByteBuffer.wrap(beforeBytes)),
                DataSources.asDataSource(ByteBuffer.wrap(centralDirectoryBytes)),
                DataSources.asDataSource(ByteBuffer.wrap(digestEocdBytes)),
                signers);

        List<Pair<byte[], Integer>> blocks = new ArrayList<>();
        blocks.add(v2.signingSchemeBlock);
        blocks.add(v3.signingSchemeBlock);
        byte[] signingBlock = ApkSigningBlockUtils.generateApkSigningBlock(blocks);
        if (beforeBytes.length % page != 0 || signingBlock.length % page != 0) {
            System.err.println("signing block is not page-aligned");
            System.exit(1);
        }
        byte[] outEocdBytes = eocdBytes.clone();
        ByteBuffer outEocd = ByteBuffer.wrap(outEocdBytes).order(ByteOrder.LITTLE_ENDIAN);
        outEocd.position(0);
        ZipUtils.setZipEocdCentralDirectoryOffset(
                outEocd, beforeBytes.length + (long) signingBlock.length);

        try (OutputStream out = Files.newOutputStream(output)) {
            out.write(beforeBytes);
            out.write(signingBlock);
            out.write(centralDirectoryBytes);
            out.write(outEocdBytes);
        }
    }

    private static KeyStore loadKeyStore(Path path, String password) throws Exception {
        byte[] bytes = Files.readAllBytes(path);
        for (String type : new String[] {"PKCS12", "JKS"}) {
            try {
                KeyStore keystore = KeyStore.getInstance(type);
                keystore.load(new java.io.ByteArrayInputStream(bytes), password.toCharArray());
                return keystore;
            } catch (Exception ignored) {
                // try the other store type
            }
        }
        System.err.println("could not read the release keystore");
        System.exit(1);
        return null;
    }

    private static int findEocd(byte[] apk) {
        int start = Math.max(0, apk.length - 22 - 65535);
        for (int offset = apk.length - 22; offset >= start; offset--) {
            if (apk[offset] == 0x50 && apk[offset + 1] == 0x4b && apk[offset + 2] == 0x05 && apk[offset + 3] == 0x06) {
                int commentLength = (apk[offset + 20] & 0xff) | ((apk[offset + 21] & 0xff) << 8);
                if (offset + 22 + commentLength == apk.length) {
                    return offset;
                }
            }
        }
        throw new IllegalArgumentException("APK has no end of central directory");
    }
}
