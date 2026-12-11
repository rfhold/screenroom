package org.screenroom.ui

internal data class RatingPresentation(val score: String, val disclosure: String)

internal fun metadataDate(retrievedAt: String) =
    if (retrievedAt.isBlank()) "No date for title information." else "Title information as of ${retrievedAt.take(10)}."

internal fun ratingPresentation(rating: org.screenroom.core.Rating?, metadataRetrievedAt: String): RatingPresentation {
    if (rating == null) return RatingPresentation("—", "No rating available. ${metadataDate(metadataRetrievedAt)}")
    val scale = java.math.BigDecimal.valueOf(rating.scale).stripTrailingZeros().toPlainString()
    val score = if (rating.votes == 0uL) "Unrated" else String.format(java.util.Locale.US, "%.1f/%s", rating.value, scale)
    val count = rating.votes?.let { if (it == 1uL) "1 vote" else "$it votes" } ?: "Vote count unavailable"
    val date = if (rating.retrievedAt.isBlank()) "No rating date." else "Rating as of ${rating.retrievedAt.take(10)}."
    return RatingPresentation(score, "${rating.provider} user rating: $score · $count. $date")
}
