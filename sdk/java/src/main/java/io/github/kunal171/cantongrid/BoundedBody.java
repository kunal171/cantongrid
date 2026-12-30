package io.github.kunal171.cantongrid;

import java.net.http.HttpResponse;
import java.nio.ByteBuffer;
import java.util.List;
import java.util.concurrent.CompletionStage;
import java.util.concurrent.Flow;

/** Bounds the bytes handed to the JDK's accumulating response subscriber. */
final class BoundedBody implements HttpResponse.BodySubscriber<byte[]> {
    private final HttpResponse.BodySubscriber<byte[]> delegate = HttpResponse.BodySubscribers.ofByteArray();
    private final int status;
    private Flow.Subscription upstream;
    private long remaining = 2 * 1024 * 1024;

    BoundedBody(int status) {
        this.status = status;
    }

    @Override
    public CompletionStage<byte[]> getBody() { return delegate.getBody(); }

    @Override
    public void onSubscribe(Flow.Subscription subscription) {
        upstream = subscription;
        delegate.onSubscribe(subscription);
    }

    @Override
    public void onNext(List<ByteBuffer> buffers) {
        for (ByteBuffer buffer : buffers) {
            remaining -= buffer.remaining();
        }
        if (remaining < 0) {
            upstream.cancel();
            delegate.onError(new CantonGridException("invalid_response", status, null));
            return;
        }
        delegate.onNext(buffers);
    }

    @Override
    public void onError(Throwable failure) { delegate.onError(failure); }

    @Override
    public void onComplete() { delegate.onComplete(); }
}
